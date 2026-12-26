//! Which calls stay if their HTTP method is not known: a rule of each language (#314, #315).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::{pass_attr, pass_module},
};
use models::RestCall;

use super::python_attributes::evaluated;

const JAVA: &str =
    "package p; import org.springframework.http.*; class Client { RestTemplate rest; String base;
    void load(String url, HttpMethod p) { rest.exchange(<URL>, p, null, X.class); }
    void go(Q q) { <CALLS> } }";

fn texts(calls: Vec<RestCall>) -> Vec<String> {
    let text = |call: RestCall| format!("{} {}", call.http_method.as_str(), call.target_uri);
    let mut found: Vec<_> = calls.into_iter().map(text).collect();
    found.sort();
    found
}

fn java(url: &str, calls: &str) -> Vec<String> {
    let code = JAVA.replace("<URL>", url).replace("<CALLS>", calls);
    texts(evaluated(&[("svc/Client.java", &code)]).restcalls)
}

#[test]
fn java_has_no_call_with_an_unknown_method() {
    for (url, calls) in [
        ("\"http://b/x\"", ""),
        ("\"http://b/x\"", "load(\"\", q.read());"),
        ("url", "load(\"http://b/x\", q.read());"),
        ("base + \"/x\"", "load(\"\", q.read());"),
        ("url", "load(\"http://b/x\", HttpMethod.TRACE);"),
    ] {
        assert_eq!(java(url, calls), [""; 0], "{url} {calls}");
    }
}

/// The unknown method of one caller says nothing about the others.
#[test]
fn java_keeps_known_methods_without_a_known_host() {
    let known = "load(\"/x\", HttpMethod.POST);";
    let unknown = "load(\"/y\", q.read());";
    for (url, prefix) in [("base + url", "{base}"), ("\"/v1\" + url", "/v1")] {
        let expected = [format!("POST {prefix}/x")];
        assert_eq!(java(url, known), expected, "{url}");
        assert_eq!(java(url, &format!("{known} {unknown}")), expected, "{url}");
    }
}

/// Without the source of the argument nothing evaluates the method.
#[test]
fn call_without_the_argument_of_its_method() {
    let python = "import requests\ndef load(p):\n    requests.request(p, 'http://b/x')\n";
    let java = JAVA
        .replace("<URL>", "\"http://b/x\"")
        .replace("<CALLS>", "");
    for (path, code, expected) in [
        ("svc/Client.java", java.as_str(), vec![]),
        ("svc/client.py", python, vec!["UNKNOWN http://b/x"]),
    ] {
        let file = dispatch_syntactic(code, path).unwrap().unwrap();
        let mut ir = build_project_ir(vec![file]);
        let calls = &mut ir.files[0].raw_restcalls;
        assert_eq!(calls.len(), 1, "{path}");
        calls[0].item.call_arguments.clear();
        let none = HashMap::new();
        let attrs = pass_attr::resolve_all(&ir, &none);
        let consts = pass_module::resolve_all(&ir, &none, &attrs);
        let found = evaluate(&ir, &none, &attrs, &consts).restcalls;
        assert_eq!(texts(found), expected, "{path}");
    }
}
