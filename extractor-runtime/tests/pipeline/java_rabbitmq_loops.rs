//! RabbitMQ in Java: exchanges, bindings and consumers in loops (#410).

use crate::pipeline::python_attributes::evaluated;

const QUEUES: &str = r#"static final String[] QUEUES = {"q1", "q2"};"#;
const READ: &str = "for (String q : QUEUES) { ch.basicConsume(q, true, null); }";
const CONSUMERS: [&str; 2] = ["Consumer - - q1", "Consumer - - q2"];

/// Role, exchange, routing key and queue of each edge of a class with `members` and a method that
/// runs `body`.
fn edges(members: &str, body: &str) -> Vec<String> {
    let code = format!("package p; class L {{ {members} void run(Channel ch) {{ {body} }} }}");
    let found = evaluated(&[("s/L.java", &code)]).message_edges;
    let found = found.iter().map(|e| {
        let fields = [&e.exchange, &e.routing_key, &e.queue];
        let [x, k, q] = fields.map(|field| field.as_deref().unwrap_or("-"));
        format!("{:?} {x} {k} {q}", e.role)
    });
    let mut found = Vec::from_iter(found);
    found.sort();
    found
}

/// The keys that a loop with `inner` binds.
fn keys(members: &str, body: &str) -> Vec<String> {
    let found = edges(members, body).into_iter();
    let keys = found.map(|edge| edge.split(' ').nth(2).unwrap_or_default().to_string());
    keys.collect()
}

#[test]
fn a_consumer_for_each_queue() {
    let bind = r#"Arrays.asList(QUEUES).forEach(n -> ch.queueBind(n, "x", "k"));"#;
    let want = [["Binding x k q1", "Binding x k q2"], CONSUMERS].concat();
    assert_eq!(edges(QUEUES, &format!("{bind} {READ}")), want);
    // By the name of a constant.
    let members =
        format!("{QUEUES} static final String Q1 = \"q1\"; static final String Q2 = \"q2\";");
    let bind = r#"ch.queueBind(Q1, "x", "k"); ch.queueBind(Q2, "x", "k");"#;
    assert_eq!(edges(&members, &format!("{bind} {READ}")), want);
}

#[test]
fn an_exchange_type_that_can_be_another_one_is_unknown() {
    let declare = r#"ch.exchangeDeclare("x", KIND);"#;
    assert!(edges(r#"String KIND = "direct";"#, declare).is_empty());
    let other = r#"static class Other { static final String KIND = "direct"; }"#;
    assert!(edges(other, declare).is_empty());
}

/// Other code can bind the queue by the name of the variable.
#[test]
fn a_consumer_keeps_its_variable_if_other_code_can_bind_it() {
    let all = r#"for (String n : QUEUES) ch.queueBind(n, "dlx", "k");"#;
    for bind in [
        "",
        r#"ch.queueBind("q1", "x", "k");"#,
        &format!("{all} for (String q : QUEUES) Binder.bind(ch, q);"),
        &format!("{all} for (String q : load()) ch.queueBind(q, \"x\", \"k\");"),
    ] {
        let found = edges(QUEUES, &format!("{bind} {READ}"));
        for consumer in CONSUMERS.iter().chain(&["Consumer - - q"]) {
            assert!(found.iter().any(|e| e == consumer), "{bind} {found:?}");
        }
    }
}

#[test]
fn an_exchange_for_each_element_with_a_type_from_a_constant() {
    for kind in [
        r#"final String KIND = "direct";"#,
        "static final BuiltinExchangeType KIND = BuiltinExchangeType.DIRECT;",
    ] {
        let declare = r#"for (String x : List.of("a", "b")) { ch.exchangeDeclare(x, KIND); }"#;
        let want = ["a", "b"].map(|x| format!("ExchangeDeclaration(Direct) {x} - -"));
        assert_eq!(edges(kind, declare), want);
    }
}

#[test]
fn an_inner_list_can_have_the_outer_variable() {
    let body = r#"for (String x : List.of("a", "b")) for (String k : List.of(x, "c")) ch.queueBind("q", "x", k);"#;
    assert_eq!(keys("", body), ["a", "b", "c", "c"]);
}

#[test]
fn a_changed_list_or_variable_gives_no_element() {
    let list = r#"static final List<String> KEYS = Arrays.asList("a", "b");"#;
    let bind = r#"for (String k : KEYS) ch.queueBind("q", "x", k);"#;
    for change in [
        "void f() { KEYS.set(0, \"c\"); }",
        "class In { void f() { KEYS.set(0, \"c\"); } }",
        "class In { void f() { L.KEYS.replaceAll(k -> \"c\"); } }",
    ] {
        assert_eq!(keys(&format!("{list} {change}"), bind), ["k"], "{change}");
    }
    let beside = "} class M { void f() { L.KEYS.set(0, \"c\"); }";
    assert_eq!(
        keys(
            &format!("{list} void go(Channel ch) {{ {bind} }} {beside}"),
            ""
        ),
        ["k"]
    );
    let other = "class In { Store KEYS; void f() { KEYS.set(0, \"c\"); } }";
    assert_eq!(keys(&format!("{list} {other}"), bind), ["a", "b"]);
    let found = keys(
        list,
        r#"for (String k : KEYS) { k = "v1." + k; ch.queueBind("q", "x", k); }"#,
    );
    assert!(
        !found.iter().any(|key| key == "a" || key == "b"),
        "{found:?}"
    );
}
