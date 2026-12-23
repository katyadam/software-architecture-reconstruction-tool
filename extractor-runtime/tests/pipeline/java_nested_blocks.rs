//! URLs in local variables declared or changed inside loops, lambdas, `switch` and other blocks.
use crate::pipeline::java_service_lookup::targets;

const GET: &str = "rest.getForObject(url, X.class);";

/// Sorted targets of the calls in a method with the statements `body`.
fn targets_of(body: &str) -> Vec<String> {
    let code = format!(
        "package p; class Client {{ RestTemplate rest; Object load(int n, List<String> xs) {{ {body} }}
        String loop() {{ for (String x : xs) {{ return \"http://a/i\"; }} return null; }}
        String closed() {{ try {{ return \"http://a/i\"; }} finally {{ close(); }} }}
        String lambda() {{ run(() -> {{ return \"http://b/i\"; }}); return \"http://a/i\"; }} }}"
    );
    let mut got = targets(&[("svc/Client.java", &code)]);
    got.sort();
    got
}

const BLOCKS: &[&str] = &[
    "for (int i = 0; i < n; i++) { $ }",
    "for (String x : xs) { $ }",
    "while (n > 0) { $ }",
    "do { $ } while (n > 0);",
    "out: while (n > 0) { $ }",
    "synchronized (this) { $ }",
    "{ $ }",
    "try { $ } catch (Exception e) { }",
    "try { $ } finally { }",
    "try { close(); } finally { $ }",
    "try (Closeable c = open()) { $ }",
    "switch (n) { case 1: $ break; }",
    "switch (n) { case 1 -> { $ } default -> { } }",
    "String s = switch (n) { case 1 -> { $ yield \"a\"; } default -> \"b\"; };",
];

#[test]
fn a_url_declared_in_a_block_has_its_value() {
    let lambdas = [
        "Runnable r = () -> { $ };",
        "xs.forEach(x -> { $ });",
        "return xs.map((x, y) -> { $ return 1; });",
        "if (xs.any(x -> { $ return true; })) { }",
    ];
    for block in BLOCKS.iter().chain(&lambdas) {
        let body = block.replace('$', &format!(r#"String url = "http://a/i"; {GET}"#));
        assert_eq!(targets_of(&body), ["http://a/i"], "{block}");
    }
}

/// The call can be before the block, and the block may not run.
#[test]
fn a_url_changed_in_a_block_keeps_both_values() {
    // Without a handler, nothing leads around the `try`.
    let always_run = ["try { $ } finally { }", "try (Closeable c = open()) { $ }"];
    for block in always_run {
        let block = block.replace('$', r#"url = "http://b/i";"#);
        let body = format!(r#"String url = "http://a/i"; {block} {GET}"#);
        assert_eq!(targets_of(&body), ["http://b/i"], "{block}");
    }
    for block in BLOCKS.iter().filter(|block| !always_run.contains(block)) {
        for (change, expected) in [
            (
                r#"url = "http://b/i";"#,
                &["http://a/i", "http://b/i"] as &[_],
            ),
            (r#"url += "/x";"#, &["http://a/i", "http://a/i/x"]),
            ("url = next();", &["http://a/i"]),
        ] {
            let block = block.replace('$', change);
            let body = format!(r#"String url = "http://a/i"; {block} {GET}"#);
            assert_eq!(targets_of(&body), expected, "{block}");
        }
    }
}

#[test]
fn a_loop_reads_what_it_assigned_the_run_before() {
    for head in ["while (n > 0)", "for (String x : xs)", "for (;;)"] {
        let body = format!(
            r#"String host = "http://a"; String url = null; {head} {{ url = host + "/i"; {GET}
            if (n > 1) {{ host = "http://b"; }} else {{ host = "http://c"; }} }}"#
        );
        let got = targets_of(&body);
        assert_eq!(got, ["http://a/i", "http://b/i", "http://c/i"], "{head}");
    }
}

#[test]
fn a_loop_keeps_the_value_of_every_run() {
    for (body, expected) in [
        (
            r#"for (String host = "http://a"; n > 0; host = "http://b") { String url = host + "/i"; $ }"#,
            &["http://a/i", "http://b/i"] as &[_],
        ),
        (
            r#"String url = "http://a/i"; while (n > 0) { String path = "i"; if (n > 1) { url = "http://b/" + path; } $ }"#,
            &["http://a/i", "http://b/i"],
        ),
        (
            r#"String url = null; for (String x : xs) { if (n > 0) { url = "http://a/i"; break; } url = "http://b/i"; } $"#,
            &["http://a/i", "http://b/i"],
        ),
        (
            r#"boolean first = true; String url = null; while (n > 0) { if (first) { url = "http://a/i"; } else { url = "http://b/i"; } $ first = !first; }"#,
            &["http://a/i", "http://b/i"],
        ),
    ] {
        assert_eq!(targets_of(&body.replace('$', GET)), expected, "{body}");
    }
    for step in ["i++", "--i", "i += 1", "i = i + 1", "i -= n"] {
        let body = format!(
            r#"int i = 1; while (i < n) {{ rest.getForObject("http://a/" + i, X.class); {step}; }}"#
        );
        assert_eq!(targets_of(&body), ["http://a/{i}"], "{step}");
    }
}

#[test]
fn cases_are_alternatives() {
    for (cases, expected) in [
        (
            r#"case 1: url += "/x"; break; case 2: { url += "/y"; break; } default: url += "/z";"#,
            &["http://a/x", "http://a/y", "http://a/z"] as &[_],
        ),
        // Goes on with the next case.
        (
            r#"case 1: url += "/x"; case 2: url += "/y"; break; default: throw e;"#,
            &["http://a/x/y", "http://a/y"],
        ),
        // The first case can end before the second one.
        (
            r#"case 1: url += "/x"; if (n > 0) break; case 2: url += "/y"; break;"#,
            &["http://a", "http://a/x", "http://a/x/y", "http://a/y"],
        ),
        (
            r#"case 1: try { url += "/x"; break; } finally { } case 2: url = "http://b"; break;"#,
            &["http://a", "http://a/x", "http://b"],
        ),
        (
            r#"case 1 -> url += "/x"; case 2 -> url += "/y";"#,
            &["http://a", "http://a/x", "http://a/y"],
        ),
    ] {
        let body = format!(r#"String url = "http://a"; switch (n) {{ {cases} }} {GET}"#);
        assert_eq!(targets_of(&body), expected, "{cases}");
    }
    let shared =
        format!(r#"switch (n) {{ case 1: String url; break; case 2: url = "http://a/i"; {GET} }}"#);
    assert_eq!(targets_of(&shared), ["http://a/i"]);
}

#[test]
fn each_catch_starts_before_the_try() {
    let body = format!(
        r#"String url = "http://a"; try {{ close(); }} catch (A e) {{ url += "/x"; }}
        catch (B e) {{ url += "/y"; }} {GET}"#
    );
    assert_eq!(targets_of(&body), ["http://a", "http://a/x", "http://a/y"]);
}

#[test]
fn variables_without_a_value_are_holes() {
    for body in [
        "for (String x : xs) { String url = \"http://a/\" + x; $ }",
        "xs.forEach(x -> { String url = \"http://a/\" + x; $ });",
        "for (int i = 0; i < n; i += 2) { String url = \"http://a/\" + i; $ }",
        "int i = 1; while (i < n) { String url = \"http://a/\" + i; $ i++; }",
        "String url = null; for (String x : xs) { if (n > 0) { url = \"http://a/\" + x; } } $",
        // `x` had a value in a block before.
        "{ String x = \"b\"; } String url = null; for (String x : xs) { if (n > 0) { url = \"http://a/\" + x; } } $",
        "{ String x = \"b\"; } for (String x : xs) { String url = \"http://a/\" + x; $ }",
        "{ String x = \"b\"; } xs.forEach(x -> { String url = \"http://a/\" + x; $ });",
    ] {
        let got = targets_of(&body.replace('$', GET));
        assert_eq!(got, ["http://a/{value}"], "{body}");
    }
    let next = format!(r#"for (String url = "http://a/i"; url != null; url = next()) {{ {GET} }}"#);
    assert_eq!(targets_of(&next), ["http://a/i"]);
}

#[test]
fn helper_returns_from_inside_a_block() {
    for helper in ["loop", "closed", "lambda"] {
        let got = targets_of(&format!("String url = {helper}(); {GET}"));
        assert_eq!(got, ["http://a/i"], "{helper}");
    }
}

/// Stays within the limits of targets per call and of the stack.
#[test]
fn many_changes_do_not_explode() {
    let cases: String = (0..600)
        .map(|n| format!("case {n}: url += \"/{n}\"; break; "))
        .collect();
    let body = format!(r#"String url = "http://a"; switch (n) {{ {cases} }} {GET}"#);
    assert_eq!(targets_of(&body).len(), 256);
    let loops = r#"for (String x : xs) { url += "/x"; } "#.repeat(40);
    let body = format!(r#"String url = "http://a"; {loops} {GET}"#);
    assert!(targets_of(&body).len() <= 256);
    let switches = "switch (n) { case 1: close(); if (n > 1) break; case 2: ".repeat(30);
    let body = format!(
        r#"String url = "http://a"; {switches} url = "http://b"; {} {GET}"#,
        "}".repeat(30)
    );
    assert_eq!(targets_of(&body), ["http://a", "http://b"]);
    let nested = "while (n > 0) { ".repeat(60);
    let body = format!(
        r#"String url = "http://a"; {nested} url = "http://b"; {} {GET}"#,
        "}".repeat(60)
    );
    assert_eq!(targets_of(&body), ["http://a", "http://b"]);
    let open = "xs.forEach(x -> { while (n > 0) { ".repeat(20);
    let close = "} }); ".repeat(20);
    let body = format!(r#"{open} String url = "http://a/i"; {GET} {close}"#);
    assert_eq!(targets_of(&body), ["http://a/i"]);
}
