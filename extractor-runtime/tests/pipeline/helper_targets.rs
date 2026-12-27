//! Which method a helper call runs, when another one has its name (#286, #287).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use python_extractor::extraction::parse::extract_syntactic;

use crate::pipeline::java_service_lookup::targets as java_targets;

const URL: &str = "http://beta/items";
/// Sorts first and has the method of every call.
const DECOY: &str =
    r#"package p; class ADecoy { String find(int n) { return "http://decoy/items"; } }"#;

/// Targets of a call inside the URL argument, through a variable, and in the body of a helper.
fn java(call: &str, members: &str, others: &[(&str, &str)]) -> [Vec<String>; 3] {
    let load = |statements: &str, helper: &str| {
        let client = format!(
            "package p; import org.lib.Library; class Client {{ RestTemplate rest; Settings config; Library library;
            void load(int n, String id) {{ {statements} }} {helper} {members} }}"
        );
        let mut files = vec![("svc/ADecoy.java", DECOY), ("svc/Client.java", &client)];
        files.extend(others);
        java_targets(&files)
    };
    let helper = format!("String url(int n, String id) {{ return {call}; }}");
    [
        load(&format!("rest.getForObject({call}, X.class);"), ""),
        load(
            &format!("String url = {call}; rest.getForObject(url, X.class);"),
            "",
        ),
        load("rest.getForObject(url(n, id), X.class);", &helper),
    ]
}

#[test]
fn java_target_by_the_declared_type() {
    let settings = [(
        "svc/Settings.java",
        r#"package p; class Settings { String find(int n) { return "http://beta/items"; } }"#,
    )];
    let implemented = [
        (
            "svc/Settings.java",
            "package p; interface Settings { String find(int n); }",
        ),
        (
            "svc/ZSettings.java",
            r#"package p; class ZSettings implements Settings { public String find(int n) { return "http://beta/items"; } }"#,
        ),
    ];
    for others in [&settings[..], &implemented[..]] {
        assert_eq!(java("config.find(n)", "", others), [[URL], [URL], [URL]]);
    }
    let overloads = r#"String find(int n) { return "http://decoy/" + n; } String find(String id) { return "http://beta/items"; }"#;
    assert_eq!(java("find(id)", overloads, &[]), [[URL], [URL], [URL]]);
}

#[test]
fn java_object_of_a_library_runs_no_project_method() {
    for got in java("library.find(n)", "", &[]) {
        assert!(!got.concat().contains("decoy"), "{got:?}");
    }
}

#[test]
fn java_object_in_a_var() {
    let settings =
        r#"package p; class Settings { String find(int n) { return "http://beta/items"; } }"#;
    for send in [
        "rest.getForObject(s.find(n), X.class);",
        "String url = s.find(n); rest.getForObject(url, X.class);",
    ] {
        // The header over two lines names the method, too.
        let client = format!(
            "package p; class Client {{ RestTemplate rest; void load(int n,\n String id) {{ var s = new Settings(); {send} }} }}"
        );
        let files = [
            ("svc/ADecoy.java", DECOY),
            ("svc/Client.java", &client),
            ("svc/Settings.java", settings),
        ];
        assert_eq!(java_targets(&files), [URL], "{send}");
    }
}

/// Without a known type the call is found by its name.
#[test]
fn java_unknown_type_keeps_the_only_method() {
    let client = "package p; class Client { RestTemplate rest; void load(int n) { String url = missing.find(n); rest.getForObject(url, X.class); } }";
    let files = [("svc/ADecoy.java", DECOY), ("svc/Client.java", client)];
    assert_eq!(java_targets(&files), ["http://decoy/items"]);
}

fn python(import: &str, send: &str, extra: &[(&str, &str)]) -> Vec<String> {
    let client = format!("import requests\n{import}\n\ndef load(n, kw):\n    {send}\n");
    let mut files = vec![
        (
            "svc/adecoy.py",
            "def find(n):\n    return 'http://decoy/items'\n",
        ),
        ("svc/client.py", &client),
    ];
    files.extend(extra);
    let records = files.iter();
    let records = records.map(|(path, code)| extract_syntactic(code, path).expect("parses"));
    let ir = build_project_ir(records.collect());
    let consts = PerFileModuleConsts::default();
    let evaluated = evaluate(&ir, &HashMap::new(), &HashMap::new(), &consts);
    let calls = evaluated.restcalls.into_iter();
    calls.map(|call| call.target_uri).collect()
}

#[test]
fn python_name_of_a_library_runs_no_project_function() {
    for send in [
        "requests.get(find(n))",
        "url = find(n)\n    requests.get(url)",
    ] {
        let got = python("from library.paths import find", send, &[]).concat();
        assert!(!got.contains("decoy"), "{send}: {got}");
    }
}

#[test]
fn python_import_with_a_fallback() {
    let urls = (
        "svc/urls.py",
        "def find(n, **options):\n    return 'http://beta/items'\n",
    );
    let import = "try:\n    from fast_urls import find\nexcept ImportError:\n    from svc.urls import find\n";
    for call in ["find(n)", "find(n, **kw)"] {
        let got = python(import, &format!("requests.get({call})"), &[urls]);
        assert_eq!(got, [URL], "{call}");
    }
}

#[test]
fn python_path_without_a_slash() {
    let urls = ("svc/urls.py", "def base(n):\n    return 'http://beta/'\n");
    let got = python(
        "from svc.urls import base",
        "requests.get(base(n) + 'items')",
        &[urls],
    );
    assert_eq!(got, [URL]);
}
