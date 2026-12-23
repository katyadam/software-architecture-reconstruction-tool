//! Base URLs of REST calls from constants of other Java classes.
use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use java_extractor::extraction::extract_syntactic;

const CLIENT: &str = "a/src/p/Client.java";

/// Target of `call(<base> + "/x")` in the package `p`, inline and through a local variable.
fn targets(imports: &str, base: &str, members: &str, others: &[(&str, &str)]) -> [String; 2] {
    [
        ("", format!(r#"{base} + "/x""#)),
        (r#"String url = $ + "/x";"#, "url".to_string()),
    ]
    .map(|(before, url)| {
        let before = before.replace('$', base);
        let client = format!(
            "package p;\n{imports}\nclass Client {{ RestTemplate rest; {members} \
             Object call() {{ {before} return rest.getForObject({url}, X.class); }} }}"
        );
        let records = others
            .iter()
            .chain([&(CLIENT, client.as_str())])
            .map(|(path, code)| extract_syntactic(code, path).expect("extraction should succeed"))
            .collect();
        let ir = evaluate(
            &build_project_ir(records),
            &HashMap::new(),
            &HashMap::new(),
            &PerFileModuleConsts::default(),
        );
        assert_eq!(ir.restcalls.len(), 1);
        ir.restcalls[0].target_uri.clone()
    })
}

#[test]
fn constant_of_another_class() {
    const BASE: &str = r#"public static final String BASE = "http://b";"#;
    let class =
        |package: &str, name: &str| format!("package {package};\nclass {name} {{ {BASE} }}");
    let own_package = ("a/src/p/Urls.java", &*class("p", "Urls"));
    let other_package = ("a/src/k/Urls.java", &*class("org.k", "Urls"));
    let nested = format!("package p;\nclass Outer {{ static class Inner {{ {BASE} }} }}");
    let interface = r#"package p; interface Urls { String BASE = "http://b"; }"#;
    let inner = format!("static class Inner {{ {BASE} }}");
    for (imports, base, members, file) in [
        ("", "Urls.BASE", "", own_package),
        ("", "Outer.Inner.BASE", "", ("a/src/p/Outer.java", &*nested)),
        ("", "Inner.BASE", &*inner, own_package),
        ("", "Urls.BASE", "", ("a/src/p/Urls.java", interface)),
        ("import org.k.Urls;", "Urls.BASE", "", other_package),
        ("import org.k.*;", "Urls.BASE", "", other_package),
        ("", "org.k.Urls.BASE", "", other_package),
        ("import static org.k.Urls.BASE;", "BASE", "", other_package),
    ] {
        let got = targets(imports, base, members, &[file]);
        assert_eq!(got, ["http://b/x", "http://b/x"], "{imports} {base}");
    }
}

#[test]
fn constant_built_from_constants() {
    let urls = r#"package p; class Urls { static final String HOST = "b"; static final String BASE = ("http://" + HOST) + ":" + Ports.HTTP; }"#;
    let ports = "package p; interface Ports { int HTTP = 80; }";
    let files = [("a/src/p/Urls.java", urls), ("a/src/p/Ports.java", ports)];
    let got = targets("", "Urls.BASE", "", &files);
    assert_eq!(got, ["http://b:80/x", "http://b:80/x"]);
}

/// The first file of the project declares the name too, for another service or class.
#[test]
fn same_named_constant_elsewhere_does_not_win() {
    let own = r#"class Urls { static final String BASE = "http://b"; }"#;
    let wrong = r#"{ static final String BASE = "http://wrong"; }"#;
    let (own_p, own_k) = (format!("package p; {own}"), format!("package org.k; {own}"));
    let wrong_in = |package: &str, name: &str| format!("package {package}; class {name} {wrong}");
    for (imports, base, own, foreign) in [
        (
            "",
            "Urls.BASE",
            &own_p,
            ("0/src/p/Urls.java", wrong_in("p", "Urls")),
        ),
        (
            "",
            "Urls.BASE",
            &own_p,
            ("0/src/p/Other.java", wrong_in("p", "Other")),
        ),
        (
            "import static org.k.Urls.BASE;",
            "BASE",
            &own_k,
            ("0/src/k/Urls.java", wrong_in("org.k", "Urls")),
        ),
    ] {
        let files = [(foreign.0, foreign.1.as_str()), ("a/src/Urls.java", own)];
        let got = targets(imports, base, "", &files);
        assert_eq!(got, ["http://b/x", "http://b/x"], "{imports} {base}");
    }
}

/// Two equally near owners, a type outside the project, a field that can change, a cycle.
#[test]
fn unclear_constant_stays_unknown() {
    let urls = |field: &str| format!("package org.k; class Urls {{ static {field}; }}");
    let (one, two) = (
        urls(r#"String BASE = "http://b""#),
        urls(r#"String BASE = "http://c""#),
    );
    let changing = urls(r#"String base = "http://b"; void set(String s) { base = s; }"#);
    let cycle = urls("String BASE = Urls.BASE + Urls.BASE");
    for (base, files) in [
        (
            "Urls.BASE",
            vec![("a/m/Urls.java", &*one), ("a/n/Urls.java", &*two)],
        ),
        ("Urls.BASE", vec![]),
        ("Urls.base", vec![("a/m/Urls.java", &*changing)]),
        ("Urls.BASE", vec![("a/m/Urls.java", &*cycle)]),
    ] {
        let got = targets("import org.k.Urls;", base, "", &files);
        assert_eq!(got, [format!("{{{base}}}/x"), "{value}/x".to_string()]);
    }
}

/// A local variable or parameter hides a constant of the same name.
#[test]
fn local_variable_hides_the_constant() {
    let code = r#"package p; class Client { RestTemplate rest; static final String BASE = "http://b";
        Object local() { String BASE = "http://c"; return rest.getForObject(BASE + "/x", X.class); }
        Object lines(String a,
            String b) { String BASE = "http://d"; return rest.getForObject(BASE + "/x", X.class); }
        Object helped() { return rest.getForObject(url() + "/x", X.class); }
        String url() { String BASE = "http://e"; return BASE; }
        Object parameter(String BASE) { return rest.getForObject(BASE + "/x", X.class); } }"#;
    let ir = evaluate(
        &build_project_ir(vec![extract_syntactic(code, CLIENT).unwrap()]),
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    );
    let got: Vec<&str> = ir.restcalls.iter().map(|c| &*c.target_uri).collect();
    assert_eq!(got, ["http://c/x", "http://d/x", "http://e/x", "{BASE}/x"]);
}

/// A helper method, also one of its arguments, sees the constant.
#[test]
fn constant_in_a_helper_method() {
    let urls = r#"package p; class Urls { static final String BASE = "http://b"; }"#;
    let files = [("a/src/p/Urls.java", urls)];
    let members = "String url() { return Urls.BASE; } String same(String url) { return url; }";
    assert_eq!(targets("", "url()", members, &files), ["http://b/x"; 2]);
    let got = targets("", "same(Urls.BASE)", members, &files);
    assert_eq!(got, ["{same(Urls.BASE)}/x", "http://b/x"]);
}

/// A sum or a changed text is not the constant's text.
#[test]
fn computed_value_is_not_the_constant() {
    let urls = r#"package p; class Urls { static final String BASE = "http://b"; static final int PORT = 80; }"#;
    let files = [("a/src/p/Urls.java", urls)];
    for base in [
        r#""http://b:" + (Urls.PORT + 1)"#,
        r#"Urls.BASE.concat("/y")"#,
    ] {
        for got in targets("", base, "", &files) {
            assert!(got.contains('{'), "{base}: {got}");
        }
    }
    let got = targets("", "(Urls.BASE + req.id)", "", &files);
    assert_eq!(got[0], "http://b{req.id}/x");
}
