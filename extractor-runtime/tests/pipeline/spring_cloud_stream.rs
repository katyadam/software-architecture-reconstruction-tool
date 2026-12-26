//! Spring Cloud Stream bindings (#136).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::{pass_attr, pass_module},
    placeholders::{bind_configuration, resolve_message_edges, scopes_in_memory},
};
use models::MessageRole;

const SEND: &str = "source.send(\"output\", o);";

fn sender(package: &str, body: &str) -> String {
    format!(
        "package x;\nimport {package}.StreamBridge;\nclass S {{\n  static final String OUT = \"output\";\n  private final StreamBridge source;\n  void send(String o) {{ {body} }}\n}}"
    )
}

fn beans(methods: &str) -> String {
    format!(
        "package x;\nimport java.util.function.*;\nimport org.springframework.context.annotation.Bean;\nclass A {{\n{methods}\n}}"
    )
}

fn bean(result: &str, name: &str) -> String {
    format!("  @Bean public {result} {name}() {{ return null; }}\n")
}

/// `> topic` for each producer and `< topic` for each consumer of a service with the class `code`,
/// the main resources `main` and the test resources `test`. A `?` ends an unknown one.
fn edges_with(code: &str, main: &str, test: &str) -> Vec<String> {
    let files = [
        ("a/pom.xml", "<project><artifactId>a</artifactId></project>"),
        ("a/src/main/java/x/A.java", code),
        ("a/src/main/resources/application.yml", main),
        ("a/src/test/resources/application.yml", test),
    ]
    .map(|(path, text)| (path.to_string(), text.to_string()));
    let scopes = scopes_in_memory(&files);
    let mut records: Vec<_> = files
        .iter()
        .filter_map(|(path, text)| dispatch_syntactic(text, path).unwrap())
        .collect();
    bind_configuration(&mut records, &scopes);
    let ir = build_project_ir(records);
    let none = HashMap::new();
    let attrs = pass_attr::resolve_all(&ir, &none);
    let consts = pass_module::resolve_all(&ir, &none, &attrs);
    let mut ir = evaluate(&ir, &none, &attrs, &consts);
    resolve_message_edges(&mut ir, &scopes);
    let shown = |role: &MessageRole| {
        if *role == MessageRole::Producer {
            ">"
        } else {
            "<"
        }
    };
    let mut found: Vec<String> = ir
        .message_edges
        .iter()
        .map(|e| {
            assert_eq!(e.topic.as_deref(), Some(e.destination.as_str()));
            let known = if e.unresolved.is_empty() { "" } else { "?" };
            format!("{} {}{known}", shown(&e.role), e.destination)
        })
        .collect();
    found.sort();
    found
}

fn edges(code: &str, main: &str) -> Vec<String> {
    edges_with(code, main, "")
}

/// Flat keys: `binding=destination ..`.
fn bindings(pairs: &str) -> String {
    let pairs = pairs.split_whitespace().filter_map(|p| p.split_once('='));
    pairs
        .map(|(b, d)| format!("spring.cloud.stream.bindings.{b}.destination: {d}\n"))
        .collect()
}

#[test]
fn a_bridge_sends_to_the_destination_of_the_binding() {
    let stream = "org.springframework.cloud.stream.function";
    let nested = "spring:\n  cloud:\n    stream:\n      bindings:\n        output:\n          destination: orders\n";
    for (body, config, expected) in [
        (SEND, nested, &["> orders"] as &[_]),
        (SEND, "a: b", &["> output"]),
        ("this.source.send(OUT, o);", nested, &["> orders"]),
        (
            "String b = \"output\"; source.send(b, \"kafka\", o);",
            nested,
            &["> orders"],
        ),
        ("source.send(read(), o);", nested, &["> read()?"]),
        ("source.send(\"a://b/c\", o);", nested, &["> a://b/c"]),
        ("source.close(\"output\");", nested, &[]),
    ] {
        assert_eq!(edges(&sender(stream, body), config), expected, "{body}");
    }
    let none: &[&str] = &[];
    assert_eq!(edges(&sender("my.own", SEND), nested), none);
}

#[test]
fn functional_beans_have_their_bindings() {
    let kstream = "KStream<A, B>";
    let join = format!("BiFunction<{kstream}, {kstream}, {kstream}>");
    for (result, pairs, expected) in [
        ("Consumer<A>", "f-in-0=t", &["< t"] as &[_]),
        ("Consumer<A>", "f=t", &["< t"]),
        ("Consumer<A>", "f=u f-in-0=t", &["< t"]),
        ("Consumer<A>", "other=u", &["< f-in-0"]),
        ("Consumer<A>", "f-in-0=${NOPE:}", &[]),
        ("Consumer<A>", "f-in-0=t,u", &["< t", "< u"]),
        ("Supplier<A>", "f-out-0=t", &["> t"]),
        ("Function<A, B>", "f-in-0=t f-out-0=u", &["< t", "> u"]),
        // The name of the bean tells no direction.
        ("Function<A, B>", "f=t", &["< f-in-0", "> f-out-0"]),
        ("Function<A, Mono<Void>>", "f-in-0=t", &["< t"]),
        (&join, "f-in-0=t f-in-1=u f-out-0=v", &["< t", "< u", "> v"]),
        (
            "Function<A, Consumer<B>>",
            "f-in-0=t f-in-1=u",
            &["< t", "< u"],
        ),
        (
            "Function<A, Function<B, C>>",
            "f-in-0=t f-out-0=u",
            &["< t", "> u"],
        ),
        ("List<Consumer<A>>", "f=t", &[]),
        ("Consumer<A>", "f-in-0=${NOPE}", &["< ${NOPE}?"]),
        ("Consumer<A>", "f-in-0=${NOPE:t}", &["< t"]),
    ] {
        let code = beans(&bean(result, "f"));
        assert_eq!(edges(&code, &bindings(pairs)), expected, "{result} {pairs}");
    }
}

#[test]
fn only_defined_functions_of_a_stream_service_are_bound() {
    let code = beans(&(bean("Function<A, B>", "f") + &bean("Consumer<A>", "g")));
    let all = bindings("f-in-0=t f-out-0=u g-in-0=v");
    let define = |d: &str| format!("spring.cloud.function.definition: {d}\n{all}");
    assert_eq!(edges(&code, &define("f")), ["< t", "> u"]);
    assert_eq!(edges(&code, &define("g;f")), ["< t", "< v", "> u"]);
    assert_eq!(
        edges(&code, &(define("f|g") + &bindings("fg-in-0=w"))),
        ["< w"]
    );
    assert_eq!(edges(&code, &define("${NOPE}")), ["< t", "< v", "> u"]);
    // Without a definition those with a binding.
    assert_eq!(edges(&code, &bindings("g-in-0=v")), ["< v"]);
    let none: &[&str] = &[];
    assert_eq!(edges(&code, "spring.cloud.function.definition: f"), none);
}

#[test]
fn names_of_beans_and_bindings_can_differ() {
    let named = beans("  @Bean(name = \"f\") Consumer<A> g() { return null; }");
    assert_eq!(edges(&named, &bindings("f-in-0=t")), ["< t"]);
    let renamed = "spring.cloud.stream.function.bindings.f-in-0: in\n";
    let code = beans(&bean("Consumer<A>", "f"));
    let config = renamed.to_string() + &bindings("in=t");
    assert_eq!(edges(&code, &config), ["< t"]);
    let config = renamed.replace(": in", ": g-in-0") + &bindings("g-in-0=t");
    assert_eq!(edges(&code, &config), ["< t"]);
    let constant = beans("  @Bean(NAME) Consumer<A> g() { return null; }");
    assert_eq!(edges(&constant, &bindings("f-in-0=t")), ["< t"]);
}

#[test]
fn configuration_counts_only_without_a_source_and_never_from_tests() {
    // The class has no such bean, as if it were written in another language.
    assert_eq!(edges("class A {}", &bindings("f-in-0=t")), ["< t"]);
    let code = beans(&bean("Consumer<A>", "f"));
    let class = "spring.cloud.function.definition: f;h\n".to_string();
    let class = class + &bindings("f-in-0=t h-in-0=u h-out-0=v");
    assert_eq!(edges(&code, &class), ["< t", "< u", "> v"]);
    let test = bindings("f-in-0=test g-in-0=test");
    assert_eq!(edges_with(&code, &bindings("f-in-0=t"), &test), ["< t"]);
    // Two profiles.
    let profiles = bindings("f-in-0=t") + "---\n" + &bindings("f-in-0=u");
    assert_eq!(edges(&code, &profiles), ["< t", "< u"]);
}

#[test]
fn a_binding_that_a_bridge_uses_is_none_of_a_bean() {
    let send = sender(
        "org.springframework.cloud.stream.function",
        "source.send(\"f\", o);",
    );
    let bean = "import java.util.function.*;\nimport org.springframework.context.annotation.Bean;\nclass S {\n  @Bean Consumer<A> f() { return null; }\n";
    let code = send.replacen("class S {", bean, 1);
    assert_eq!(edges(&code, &bindings("f=t")), ["< f-in-0", "> t"]);
}
