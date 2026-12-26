//! Java calls outside of methods and constructors (#237, #238).
use std::collections::HashMap;

use extractor_runtime::pipeline::{build_project_ir, evaluate, pass3::pass_module};
use java_extractor::extraction::extract_syntactic;
use models::ir::{evaluted::EvaluatedIR, project::ProjectIR};

const GET: &str = r#"rest.getForObject("http://b/x", X.class)"#;
const GET_BASE: &str = r#"rest.getForObject(BASE + "/x", X.class)"#;

fn project(code: &str) -> ProjectIR {
    let code = format!("package p;\nimport org.springframework.kafka.core.KafkaTemplate;\n{code}");
    build_project_ir(vec![
        extract_syntactic(&code, "a/src/p/A.java").expect("extraction should succeed"),
    ])
}

fn evaluated(code: &str) -> EvaluatedIR {
    let none = HashMap::new();
    let ir = project(code);
    let modules = pass_module::resolve_all(&ir, &none, &HashMap::new());
    evaluate(&ir, &none, &HashMap::new(), &modules)
}

fn targets(code: &str) -> Vec<String> {
    let calls = evaluated(code).restcalls.into_iter();
    calls.map(|call| call.target_uri).collect()
}

/// In a class with a client.
fn in_class(members: &str) -> Vec<String> {
    targets(&format!(
        "class A {{ static RestTemplate rest = new RestTemplate(); {members} }}"
    ))
}

#[test]
fn literal_targets() {
    for members in [
        format!("String s = {GET};"),
        format!("static {{ {GET}; }}"),
        format!("{{ {GET}; }}"),
        format!("Runnable r = () -> {GET};"),
        format!("Runnable r = new Runnable() {{ String s = {GET}; public void run() {{ }} }};"),
    ] {
        assert_eq!(in_class(&members), ["http://b/x"], "{members}");
    }
    for code in [
        format!("record A(String id) {{ static RestTemplate rest = null; A {{ {GET}; }} }}"),
        format!("enum A {{ ONE; static RestTemplate rest = null; static {{ {GET}; }} }}"),
        format!("enum A {{ ONE({GET}); static RestTemplate rest = null; A(X x) {{ }} }}"),
        format!("interface A {{ RestTemplate rest = null; X S = {GET}; }}"),
        format!("interface A {{ RestTemplate rest = null; default void f() {{ {GET}; }} }}"),
    ] {
        assert_eq!(targets(&code), ["http://b/x"], "{code}");
    }
}

#[test]
fn values_of_the_type_and_the_block() {
    for members in [
        format!(r#"static final String BASE = "http://b"; X x = {GET_BASE};"#),
        format!(r#"static {{ String BASE = "http://b"; {GET_BASE}; }}"#),
        format!(r#"static {{ String BASE = "http://b"; {GET_BASE}; BASE = "http://c"; }}"#),
        r#"static String url() { return "http://b/x"; } X x = rest.getForObject(url(), X.class);"#
            .to_string(),
        r#"static X get(String u) { return rest.getForObject(u, X.class); } X x = get("http://b/x");"#
            .to_string(),
    ] {
        assert_eq!(in_class(&members), ["http://b/x"], "{members}");
    }
}

#[test]
fn unknown_values_stay_unknown() {
    let field = r#"static String BASE = "http://b";"#;
    for members in [
        // Another block, a parameter, a later value.
        format!(r#"static {{ String BASE = "http://b"; }} static {{ {GET_BASE}; }}"#),
        format!("{field} Function<String, X> f = BASE -> {GET_BASE};"),
        format!("{field} X x = {GET_BASE}; A(String b) {{ BASE = b; }}"),
    ] {
        assert_eq!(in_class(&members), ["{BASE}/x"], "{members}");
    }
}

#[test]
fn namesakes_in_two_types() {
    let class = |name: &str, base: &str| {
        format!(
            "class {name} {{ static RestTemplate rest = null; \
             static final String BASE = {base}; static {{ {GET_BASE}; }} }}"
        )
    };
    let known = class("A", r#""http://b""#) + &class("B", r#""http://c""#);
    assert_eq!(targets(&known), ["http://b/x", "http://c/x"]);
    let open = class("A", r#""http://b""#) + &class("B", r#"System.getenv("B")"#);
    assert_eq!(targets(&open), ["http://b/x", "{BASE}/x"]);
}

/// A final field that a block sets, and the field of the class above an anonymous one.
#[test]
fn other_fields_of_the_name() {
    let set_later = format!(
        r#"class A {{ static final String BASE = "http://b"; }}
        class B {{ static RestTemplate rest = null; static final String BASE;
        static {{ BASE = System.getenv("B"); }} static X x = {GET_BASE}; }}"#
    );
    assert_eq!(targets(&set_later), ["{BASE}/x"]);
    let inherited = format!(
        r#"class Job {{ protected String BASE = System.getenv("B"); }}
        class A {{ static RestTemplate rest = null; static final String BASE = "http://b";
        Job j = new Job() {{{{ {GET_BASE}; }}}}; }}"#
    );
    assert_eq!(targets(&inherited), ["{BASE}/x"]);
}

/// A local of a double-brace block, and one of a block that makes an object like a field does.
#[test]
fn locals_of_blocks_stay_there() {
    let braces = format!(
        r#"class B {{ static final String BASE = "http://b"; }}
        class A {{ static RestTemplate rest = null; Map<String, X> m = new HashMap<>() {{{{
        String BASE = System.getenv("B"); put("a", {GET_BASE}); }}}}; }}"#
    );
    assert_eq!(targets(&braces), ["{BASE}/x"]);
    let code = r#"class C { RestTemplate rest; String base; C(String base) { this.base = base; }
        X get(String u) { return rest.getForObject(base + u, X.class); } }
        class A { static { String url = "http://c"; new C(url).toString(); }
        static String url = "http://b"; static C c = new C(url);
        X f() { return c.get("/x"); } }"#;
    assert!(targets(code).contains(&"http://b/x".to_string()));
}

#[test]
fn objects_of_two_blocks_stay_apart() {
    let code = r#"class C { RestTemplate rest; String base; C(String base) { this.base = base; }
        X get(String u) { return rest.getForObject(base + u, X.class); } }
        class A { static { C c = new C("http://b"); c.get("/x"); }
        static { C c = new C("http://c"); c.get("/y"); } }"#;
    assert_eq!(targets(code), ["http://b/x", "http://c/y"]);
}

#[test]
fn types_of_two_blocks_stay_apart() {
    let code = r#"class C { RestTemplate rest; X get(String u) { return rest.getForObject(u, X.class); } }
        class D { X get(String u) { return null; } }
        class A { static { C c = new C(); } static { D c = new D(); c.get("http://b/x"); } }"#;
    assert_eq!(targets(code), ["{u}"]);
}

#[test]
fn only_initializers_with_calls_are_functions() {
    let code = format!(
        "class A {{ static Logger log = Loggers.of(A.class); static RestTemplate rest = null; \
         X x = {GET}; }}"
    );
    let names = evaluated(&code).callables;
    assert_eq!(names.len(), 1);
    assert!(names[0].signature.starts_with("class:A/<module>@"));
}

#[test]
fn topics() {
    let code = r#"class A { static KafkaTemplate<String, String> kafka;
        static { String t = "orders"; kafka.send(t, "x"); } }
        interface B { KafkaTemplate<String, String> events = null;
        default void f() { events.send("paid", "x"); } }"#;
    let edges = evaluated(code).message_edges.into_iter();
    let topics: Vec<_> = edges.map(|edge| edge.destination).collect();
    assert_eq!(topics, ["orders", "paid"]);
}
