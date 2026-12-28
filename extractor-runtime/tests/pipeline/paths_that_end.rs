//! Values of a path that ends in `throw`, `raise` or `return` do not count after it, unless a
//! handler catches the error (#252, #254).

use crate::pipeline::call_site_values::{destinations, java, python};

const A: &str = "http://a/i";
const B: &str = "http://b/i";
/// The value of a path that does not lead to the call.
const D: &str = "http://d/i";

/// `GET` calls `url`; `A`, `B` and `D` are URLs.
fn assert_targets(targets: fn(&str) -> Vec<String>, cases: &[(&str, &[&str])]) {
    for (body, expected) in cases {
        let code = [("A", A), ("B", B), ("D", D)]
            .iter()
            .fold(body.to_string(), |code, (name, url)| {
                code.replace(&format!("= {name}"), &format!("= {url:?}"))
            });
        let mut got = targets(&code);
        got.sort();
        got.dedup();
        assert_eq!(got, *expected, "{body}");
    }
}

#[test]
fn java_paths_end() {
    assert_targets(
        java,
        &[
            (
                "String url = A; if (n > 0) { url = D; throw new E(url); } GET;",
                &[A],
            ),
            (
                "String url = A; switch (n) { case 1: url = B; break; default: url = D; throw e; } GET;",
                &[B],
            ),
            (
                "String url = A; for (String x : xs) { if (n > 0) { url = D; throw e; } GET; } GET;",
                &[A],
            ),
            (
                "String url = A; for (String x : xs) { if (n > 0) { url = D; return; } GET; } GET;",
                &[A],
            ),
            (
                "String url = A; while (true) { if (n > 3) { url = B; break; } if (n > 2) { url = D; throw e; } } GET;",
                &[A, B],
            ),
            (
                "String url = D; try { url = A; } catch (E e) { System.exit(1); } GET;",
                &[A],
            ),
            (
                "String url = A; int k = switch (n) { case 1 -> { url = B; if (m > 0) yield 1; throw e; } default -> 0; }; GET;",
                &[A, B],
            ),
            // A `continue` of the outer loop.
            (
                "String url = A; outer: for (String x : xs) { GET; url = B; for (String y : xs) { if (n > 0) continue outer; } throw e; }",
                &[A, B],
            ),
            (
                "String url = A; for (String x : xs) { GET; url = B; switch (n) { case 1: continue; } throw e; }",
                &[A, B],
            ),
            // The call is on the path that ends.
            (
                "String url = A; for (String x : xs) { if (n > 0) { url = B; GET; throw e; } }",
                &[B],
            ),
            (
                "String url = D; try { url = A; } catch (E e) { throw e; } GET;",
                &[A],
            ),
            (
                "String url = A; try { if (n > 0) { url = D; throw e; } } finally { log(n); } GET;",
                &[A],
            ),
        ],
    );
}

#[test]
fn java_errors_lead_to_their_handlers() {
    assert_targets(
        java,
        &[
            (
                "String url = A; try { if (n > 0) { url = B; throw e; } } catch (E e) { log(e); } GET;",
                &[A, B],
            ),
            // Another error than that of the inner handler.
            (
                "String url = A; try { try { if (n > 0) { url = B; throw e; } } catch (E1 e) { return; } } catch (E2 e) { log(e); } GET;",
                &[A, B],
            ),
            (
                "String url = A; for (String x : xs) { GET; try { if (n > 0) { url = B; throw e; } } catch (E e) { log(e); } }",
                &[A, B],
            ),
            // The call before the `return` can fail.
            (
                "String url = A; while (true) { GET; try { if (n > 0) { url = B; run(); return; } } catch (E e) { log(e); } }",
                &[A, B],
            ),
            (
                "String url = A; try { if (n > 0) { url = B; throw e; } } finally { GET; }",
                &[A, B],
            ),
            // The `try` always ends, but a call in it can fail before.
            (
                "for (String x : xs) { String url = A; try { url = B; run(url); continue; } catch (E e) { log(e); } GET; }",
                &[A, B],
            ),
            (
                "String url = A; try { if (n > 0) { url = D; run(url); return; } else { throw e; } } catch (E e) { log(e); } GET;",
                &[A],
            ),
            // The handler replaces the value of the error.
            (
                "String url = A; try { if (n > 0) { url = D; throw e; } } catch (E e) { url = B; } GET;",
                &[A, B],
            ),
            (
                "String url = D; try { url = D; throw e; } catch (E e) { url = B; } GET;",
                &[B],
            ),
        ],
    );
}

#[test]
fn python_paths_end() {
    assert_targets(
        python,
        &[
            (
                "    url = A\n    if n:\n        url = D\n        raise E(url)\n    GET\n",
                &[A],
            ),
            (
                "    url = A\n    for x in xs:\n        if x:\n            url = D\n            raise E(url)\n        GET\n    GET\n",
                &[A],
            ),
            (
                "    url = A\n    for x in xs:\n        if x:\n            url = D\n            return\n    else:\n        GET\n",
                &[A],
            ),
            (
                "    url = A\n    for x in xs:\n        if x:\n            url = B\n            GET\n            raise E(url)\n",
                &[B],
            ),
            // A `break` leads behind the loop.
            (
                "    url = A\n    for x in xs:\n        url = B\n        break\n    GET\n",
                &[A, B],
            ),
            (
                "    url = D\n    try:\n        url = A\n    except E:\n        raise\n    GET\n",
                &[A],
            ),
            (
                "    url = D\n    try:\n        url = A\n    except E:\n        sys.exit(1)\n    GET\n",
                &[A],
            ),
            (
                "    url = D\n    try:\n        n()\n    except E:\n        raise\n    else:\n        url = A\n    GET\n",
                &[A],
            ),
        ],
    );
}

#[test]
fn python_errors_lead_to_their_handlers() {
    assert_targets(
        python,
        &[
            (
                "    url = A\n    try:\n        if n:\n            url = B\n            raise E(url)\n    except E:\n        pass\n    GET\n",
                &[A, B],
            ),
            (
                "    url = A\n    if n:\n        with suppress(E):\n            url = B\n            raise E(url)\n    GET\n",
                &[A, B],
            ),
            (
                "    url = A\n    for x in xs:\n        GET\n        url = B\n        with suppress(E):\n            return n()\n",
                &[A, B],
            ),
            // Not the function of the same name that ends the program.
            (
                "    def quit(x):\n        n(x)\n    url = A\n    if n:\n        url = B\n        quit(url)\n    GET\n",
                &[A, B],
            ),
            (
                "    base = \"http://a\"\n    if n:\n        base = \"http://b\"\n    url = None\n    try:\n        url = f\"{base}/i\"\n    except E:\n        pass\n    GET\n",
                &[A, B],
            ),
            // A name without a value on that path costs only its statement.
            (
                "    url = A\n    try:\n        if n:\n            url = MISSING + n\n            return\n    except E:\n        pass\n    GET\n",
                &[A],
            ),
            (
                "    url = A\n    try:\n        y = n()\n        return y\n    except E:\n        pass\n    GET\n",
                &[A],
            ),
            // The error came before the assignment (#254).
            (
                "    url = A\n    try:\n        url = n()\n    except E:\n        pass\n    GET\n",
                &[A],
            ),
            (
                "    url = A\n    try:\n        url = B\n    except E:\n        pass\n    GET\n",
                &[A, B],
            ),
            // The value of the error is not the last one of the `try`.
            (
                "    try:\n        url = B\n        if n:\n            raise E()\n        url = A\n    except E:\n        pass\n    GET\n",
                &[A, B],
            ),
            // The error leaves the inner `try`: from its `else`, as another one than its handler
            // takes, and behind its `finally`.
            (
                "    url = A\n    try:\n        try:\n            n()\n        except E1:\n            pass\n        else:\n            url = B\n            raise E2()\n    except E2:\n        pass\n    GET\n",
                &[A, B],
            ),
            (
                "    url = A\n    try:\n        try:\n            if n:\n                url = B\n                raise E2()\n        except E1:\n            url = A\n    except E2:\n        pass\n    GET\n",
                &[A, B],
            ),
            (
                "    url = A\n    try:\n        try:\n            url = D\n            raise E()\n        finally:\n            url = B\n    except E:\n        pass\n    GET\n",
                &[A, B],
            ),
            (
                "    url = A\n    try:\n        try:\n            raise E()\n        finally:\n            url = B\n            raise E()\n    except E:\n        x = 1\n    GET\n",
                &[A, B],
            ),
            (
                "    url = A\n    try:\n        url = B\n        n()\n    except E:\n        x = 1\n    else:\n        raise E()\n    GET\n",
                &[A, B],
            ),
            // No handler takes an error of the `else`.
            (
                "    url = A\n    try:\n        n()\n    except E:\n        pass\n    else:\n        if n:\n            url = D\n            raise E()\n    GET\n",
                &[A],
            ),
        ],
    );
}

/// Only the `abort` of a framework always raises.
#[test]
fn python_abort_ends_the_path() {
    let load = "    url = A\n    if n:\n        url = D\n        CALL(404)\n    GET\n";
    for (import, call, ends) in [
        ("from flask import abort", "abort", true),
        ("from flask import abort as http_abort", "http_abort", true),
        ("import flask", "flask.abort", true),
        ("from jobs import abort", "abort", false),
        ("import flask", "n.abort", false),
        (
            "from flask import abort\n    abort = n.stop",
            "abort",
            false,
        ),
        (
            "from flask import abort\n    from jobs import abort",
            "abort",
            false,
        ),
        ("def abort(x):\n        n(x)", "abort", false),
    ] {
        let body = format!("    {import}\n{}", load.replace("CALL", call));
        let expected: &[&str] = if ends { &[A] } else { &[A, D] };
        assert_targets(python, &[(&body, expected)]);
    }
}

#[test]
fn topics_of_paths_that_end_do_not_count() {
    let java = r#"package p; import org.springframework.kafka.core.KafkaTemplate;
        class S { KafkaTemplate<String, String> kafkaTemplate; void send(int n) {
        String t = "a"; if (n > 0) { t = "d"; throw new E(t); } kafkaTemplate.send(t, "m"); } }"#;
    let python = "producer = KafkaProducer()\n\ndef send(m):\n    t = \"a\"\n    for x in m:\n        if x:\n            t = \"d\"\n            raise E(t)\n        producer.send(t, x)\n";
    for (path, code) in [("svc/S.java", java), ("svc/s.py", python)] {
        let edges = destinations(path, code);
        assert_eq!(edges, [(None, Some("a".to_string()), false)], "{path}");
    }
}

/// `None` before a `try` is no destination.
#[test]
fn a_topic_assigned_in_a_try_has_its_value() {
    for (body, topic) in [
        (
            "        t = \"a\"\n    except E:\n        pass\n",
            Some("a"),
        ),
        (
            "        t = \"a\"\n        if m:\n            raise E(t)\n    except E:\n        pass\n",
            Some("a"),
        ),
        (
            "        t = \"a\"\n        return n(t)\n    except E:\n        pass\n",
            Some("a"),
        ),
        (
            "        t = n()\n        t = \"a\"\n        if m:\n            raise E(t)\n    except E:\n        pass\n",
            Some("a"),
        ),
        // The value from before is not known.
        (
            "        t = \"a\"\n        if m:\n            raise E(t)\n        n()\n    except E:\n        n()\n",
            Some("a"),
        ),
        ("        t = \"a\"\n    except E:\n        t = m.x\n", None),
        ("        t = \"a\"\n    except E:\n        t = m\n", None),
        ("        n()\n    except E:\n        pass\n", None),
    ] {
        let code = format!(
            "producer = KafkaProducer()\n\ndef send(m, n):\n    t = None\n    try:\n{body}    producer.send(t, m)\n"
        );
        let edges = destinations("svc/s.py", &code);
        match topic {
            Some(topic) => assert_eq!(edges, [(None, Some(topic.to_string()), false)], "{body}"),
            None => assert!(matches!(&edges[..], [(_, _, true)]), "{body}: {edges:?}"),
        }
    }
}

/// The ways to the handlers would grow exponentially here, and the test would not end (#271).
#[test]
fn deeply_nested_handlers_take_no_time() {
    let (mut java_code, mut python_code) = ("run(url);".to_string(), "n()".to_string());
    for k in 0..30 {
        java_code = format!(
            "try {{ {java_code} if (n == {k}) {{ url = B; throw e; }} }} catch (E e) {{ log(e); }}"
        );
        let inside = python_code.replace('\n', "\n    ");
        python_code = format!(
            "try:\n    {inside}\n    if n == {k}:\n        url = B\n        raise E()\nexcept E:\n    x = {k}"
        );
    }
    let body = format!("String url = A; {java_code} GET;");
    assert_targets(java, &[(&body, &[A, B])]);
    let body = format!("url = A\n{python_code}\nGET").replace('\n', "\n    ");
    assert_targets(python, &[(&format!("    {body}\n"), &[A, B])]);
    let nested = python_code.replace('\n', "\n    ");
    let helper = format!(
        "    def find():\n        url = A\n        {}\n        return url\n    url = find()\n    GET\n",
        nested.replace('\n', "\n    ")
    );
    assert_targets(python, &[(&helper, &[A, B])]);
}
