//! A call sees the values its variables have at its own position (#246).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::{pass_attr, pass_module},
};
use models::ir::evaluted::EvaluatedIR;

pub(super) fn evaluated(path: &str, code: &str) -> EvaluatedIR {
    let ir = build_project_ir(vec![dispatch_syntactic(code, path).unwrap().unwrap()]);
    let none = HashMap::new();
    let attrs = pass_attr::resolve_all(&ir, &none);
    let module_consts = pass_module::resolve_all(&ir, &none, &attrs);
    evaluate(&ir, &none, &attrs, &module_consts)
}

pub(super) fn targets(path: &str, code: &str) -> Vec<String> {
    let calls = evaluated(path, code).restcalls.into_iter();
    calls.map(|call| call.target_uri).collect()
}

/// `GET` in `body` stands for a call of `url`.
pub(super) fn java(body: &str) -> Vec<String> {
    let body = body.replace("GET", "rest.getForObject(url, X.class)");
    let code = format!(
        "package p; class Client {{ RestTemplate rest; String url;
        void load(int n, List<String> xs) {{ {body} }} }}"
    );
    targets("svc/Client.java", &code)
}

pub(super) fn python(body: &str) -> Vec<String> {
    let body = body.replace("GET", "requests.get(url)");
    targets(
        "svc/client.py",
        &format!("import requests\n\ndef load(n, xs):\n{body}"),
    )
}

const A: &str = "http://a/i";
const B: &str = "http://b/i";

#[test]
fn java_calls_see_the_values_before_them() {
    for (body, expected) in [
        (r#"String url = "A"; GET; url = "B"; GET;"#, &[A, B] as &[_]),
        (
            r#"if (n > 0) { String url = "A"; GET; return; } String url = "B"; GET;"#,
            &[A, B],
        ),
        (
            r#"String url = "A"; if (n > 0) { url = "B"; log(url); return; } GET;"#,
            &[A],
        ),
        (
            r#"String url; if (n > 0) { url = "A"; GET; } else { url = "B"; log(url); }"#,
            &[A],
        ),
        (
            r#"String url = "A"; if (GET != null) { url = "B"; log(url); }"#,
            &[A],
        ),
        (r#"String url = "A"; url = GET;"#, &[A]),
        // Values of the run before.
        (
            r#"String url = "A"; while (n > 0) { GET; url = "B"; }"#,
            &[A, B],
        ),
        (
            r#"for (String x : xs) { if (n > 0) continue; String url = "A"; GET; }"#,
            &[A],
        ),
        // The error can come before or after the assignment.
        (
            r#"String url = "A"; try { url = "B"; run(); } catch (Exception e) { GET; }"#,
            &[A, B],
        ),
        (
            r#"xs.forEach(x -> { String url = "A"; GET; url = "B"; GET; });"#,
            &[A, B],
        ),
        // The handler returned.
        (
            r#"String url = "A"; try { run(); } catch (Exception e) { url = "B"; log(url); return; } GET;"#,
            &[A],
        ),
        (
            r#"String url = "A"; try { run(); } catch (E1 e) { url = "B"; log(url); return; } catch (E2 e) { log(e); } GET;"#,
            &[A],
        ),
        // A local variable of the `try`.
        (
            r#"String url = "A"; try { String b = "B"; url = b; run(); } catch (Exception e) { GET; }"#,
            &[A, B],
        ),
        // `finally` also runs after the `return` of its `try`, but not after others.
        (
            r#"String url = "A"; try { if (n > 0) { url = "B"; return; } } finally { GET; }"#,
            &[A, B],
        ),
        (
            r#"String url = "A"; if (n > 0) { url = "B"; return; } try { run(); } finally { GET; }"#,
            &[A],
        ),
        // The field `url`, not the variable of the finished block.
        (
            r#"for (String x : xs) { String url = "A"; log(url); } GET;"#,
            &["{url}"],
        ),
    ] {
        let mut got = java(
            &body
                .replace("\"A\"", &format!("{A:?}"))
                .replace("\"B\"", &format!("{B:?}")),
        );
        got.sort();
        assert_eq!(got, expected, "{body}");
    }
}

#[test]
fn python_calls_see_the_values_before_them() {
    for (body, expected) in [
        (
            "    url = A\n    GET\n    url = B\n    GET\n",
            &[A, B] as &[_],
        ),
        (
            "    if n:\n        url = A\n        GET\n        return\n    url = B\n    GET\n",
            &[A, B],
        ),
        (
            "    if n:\n        url = A\n        GET\n    else:\n        url = B\n        print(url)\n",
            &[A],
        ),
        (
            "    url = A\n    try:\n        url = B\n        n()\n    except ValueError:\n        GET\n",
            &[A, B],
        ),
        (
            "    url = A\n    try:\n        n()\n    except KeyError:\n        url = B\n    except ValueError:\n        GET\n",
            &[A],
        ),
        (
            "    try:\n        url = A\n    finally:\n        GET\n",
            &[A],
        ),
        (
            "    url = A\n    try:\n        if n:\n            url = B\n            return\n    finally:\n        GET\n",
            &[A, B],
        ),
        (
            "    url = A\n    if n:\n        url = B\n        return\n    try:\n        n()\n    finally:\n        GET\n",
            &[A],
        ),
        // Without a known value it is a hole.
        (
            "    try:\n        url = n + \"/a\"\n        n()\n        url = n + \"/b\"\n    except ValueError:\n        GET\n",
            &["{n()}/a", "{n()}/b"],
        ),
        // No error: the handler did not run.
        (
            "    url = A\n    try:\n        n()\n    except ValueError:\n        url = B\n    else:\n        GET\n",
            &[A],
        ),
        // Runs at an unknown later time.
        (
            "    url = A\n    def send():\n        GET\n    send()\n    url = B\n    send()\n",
            &[A, B],
        ),
        (
            "    url = A\n    send = lambda: GET\n    if n:\n        url = B\n    send()\n",
            &[A, B],
        ),
        (
            "    url = A\n    try:\n        send = lambda: GET\n        n()\n    except ValueError:\n        url = B\n    send()\n",
            &[A, B],
        ),
        // Joined values inside joined values.
        (
            "    if n == 1:\n        url = A\n    elif n == 2:\n        url = B\n    else:\n        url = A\n    GET\n",
            &[A, B],
        ),
    ] {
        let mut got = python(
            &body
                .replace("= A", &format!("= {A:?}"))
                .replace("= B", &format!("= {B:?}")),
        );
        got.sort();
        assert_eq!(got, expected, "{body}");
    }
}

/// Both methods share one syntax tree, but the calls stand at different places in the file.
#[test]
fn methods_with_equal_text_have_the_same_targets() {
    let method = format!(
        "void load() {{ String url = {A:?}; rest.getForObject(url, X.class); url = {B:?}; log(url); }}"
    );
    let code = format!(
        "package p; class C {{ RestTemplate rest; {method} }} class D {{ RestTemplate rest; int n; {method} }}"
    );
    assert_eq!(targets("svc/C.java", &code), [A, A]);
}

/// `(exchange, topic, unresolved)` of each edge.
pub(super) fn destinations(path: &str, code: &str) -> Vec<(Option<String>, Option<String>, bool)> {
    let edges = evaluated(path, code).message_edges.into_iter();
    edges
        .map(|e| (e.exchange, e.topic, !e.unresolved.is_empty()))
        .collect()
}

#[test]
fn topics_in_local_variables_have_the_values_at_the_call() {
    let topics = |path: &str, code: &str| -> Vec<String> {
        let edges = evaluated(path, code).message_edges;
        assert!(edges.iter().all(|edge| edge.unresolved.is_empty()));
        edges.into_iter().filter_map(|edge| edge.topic).collect()
    };
    let java = r#"package p; import org.springframework.kafka.core.KafkaTemplate;
        class S { KafkaTemplate<String, String> kafkaTemplate; void send(int n) {
        String t = "a"; kafkaTemplate.send(t, "m"); if (n > 0) { t = "b"; } else { t = "c"; }
        kafkaTemplate.send(t, "m"); t = "d"; } }"#;
    assert_eq!(topics("svc/S.java", java), ["a", "b", "c"]);
    let python = "producer = KafkaProducer()\n\ndef send(m):\n    t = \"a\"\n    producer.send(t, m)\n    t = \"b\"\n    producer.send(t, m)\n    t = \"c\"\n";
    assert_eq!(topics("svc/s.py", python), ["a", "b"]);
}

#[test]
fn a_topic_without_a_known_value_stays_unresolved() {
    for body in [
        "def send(m, topic=None):\n",
        "def send(m):\n    topic = \"a\"\n    topic += m.name\n",
        "def send(m):\n    topic = \"a\"\n    for topic, x in m:\n        print(x)\n",
        "def send(m):\n    topic = m.topic\n    if m:\n        topic = \"a\"\n",
        "def send(m, names):\n    topic = \".\".join(names)\n",
        "def send(m):\n    topic = \"ORDERS\".lower()\n",
    ] {
        let code = format!("producer = KafkaProducer()\n\n{body}    producer.send(topic, m)\n");
        let edges = destinations("svc/s.py", &code);
        assert!(matches!(&edges[..], [(_, _, true)]), "{body}: {edges:?}");
    }
}

#[test]
fn values_of_two_fields_are_not_combined() {
    let code = r#"package p; import org.springframework.amqp.rabbit.core.RabbitTemplate;
        class S { RabbitTemplate rabbitTemplate; void send(int n, Object m) { String ex; String rk;
        if (n > 0) { ex = "orders"; rk = "created"; } else { ex = "payments"; rk = "settled"; }
        rabbitTemplate.convertAndSend(ex, rk, m); } }"#;
    let edges = destinations("svc/S.java", code);
    assert!(matches!(&edges[..], [(_, _, true)]), "{edges:?}");
}

/// A name that a comprehension or a lambda binds is not the outer variable.
#[test]
fn a_topic_bound_by_an_inner_scope_stays_unresolved() {
    for call in [
        "[producer.send(topic, m) for topic in m]",
        "m.on(lambda topic: producer.send(topic, m))",
    ] {
        let code =
            format!("producer = KafkaProducer()\n\ndef send(m):\n    topic = \"a\"\n    {call}\n");
        let edges = destinations("svc/s.py", &code);
        assert!(matches!(&edges[..], [(_, _, true)]), "{call}: {edges:?}");
    }
}

#[test]
fn a_queue_in_a_local_variable_is_the_destination() {
    let send = |call: &str| {
        let code = format!(
            r#"package p; import org.springframework.amqp.rabbit.core.RabbitTemplate; import com.rabbitmq.client.Channel;
            class S {{ RabbitTemplate rabbitTemplate; Channel channel; void send(int n, Object m) {{
            String q; if (n > 0) {{ q = "a"; }} else {{ q = "b"; }} {call} }} }}"#
        );
        let edges = evaluated("svc/S.java", &code).message_edges.into_iter();
        edges.map(|edge| edge.destination).collect::<Vec<_>>()
    };
    assert_eq!(send("rabbitTemplate.convertAndSend(q, m);"), ["a", "b"]);
    assert_eq!(send(r#"channel.basicPublish("", q, null, m);"#), ["a", "b"]);
}

/// One statement of a `try` that fails does not hide the others.
#[test]
fn module_constants_in_a_try_have_a_value() {
    let code = format!(
        "import requests\ntry:\n    client = foo\n    URL = {A:?}\nexcept ImportError:\n    pass\n\ndef load():\n    requests.get(URL)\n"
    );
    assert_eq!(targets("svc/client.py", &code), [A]);
}
