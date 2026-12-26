//! URLs with parentheses, casts, character literals and variables declared together.
use crate::pipeline::java_service_lookup::targets;

/// Target of `rest.getForObject(<url>, ..)` after the statements `before`.
fn target(before: &str, url: &str) -> Vec<String> {
    let client = format!(
        "package p; class Client {{ RestTemplate rest; String base;
        Object load(int page, Object id) {{ {before} return rest.getForObject({url}, X.class); }} }}"
    );
    targets(&[("svc/Client.java", &client)])
}

#[test]
fn parentheses_and_casts_keep_the_value() {
    let before = r#"Object host = "beta"; String url = (String) "http://beta/items";"#;
    for url in [
        r#"("http://beta/items")"#,
        r#"("http://beta" + "/items")"#,
        r#""http://" + ("beta") + "/items""#,
        r#""http://" + (host) + "/items""#,
        r#""http://" + (String) host + "/items""#,
        "(url)",
        "((String) url)",
        r#"(String) ("http://" + host + "/items")"#,
    ] {
        assert_eq!(target(before, url), ["http://beta/items"], "{url}");
    }
}

#[test]
fn what_can_be_another_value_stays_a_hole() {
    for (operand, hole) in [
        ("(page + 1)", "{(page + 1)}"),
        ("(1 + 2)", "{(1 + 2)}"),
        ("(1L + page)", "{(1L + page)}"),
        ("('a' + 1)", "{('a' + 1)}"),
        (r#"("ab".length() + 1)"#, r#"{("ab".length() + 1)}"#),
        (r#"("x/" + (page + 1))"#, "x/{(page + 1)}"),
        (r#"(1 + 2 + "/x")"#, "{$value}/x"),
        (
            r#"("x".equals(id) ? "a" + "b" : "c")"#,
            r#"{("x".equals(id) ? "a" + "b" : "c")}"#,
        ),
        ("(char) 47", "{(char) 47}"),
        ("(id)", "{id}"),
        ("(this.base)", "{this.base}"),
    ] {
        let url = format!(r#""http://beta/items/" + {operand}"#);
        let expected = format!("http://beta/items/{hole}");
        assert_eq!(target("", &url), [expected], "{operand}");
    }
}

#[test]
fn a_passed_number_is_not_joined() {
    let client = r#"package p; class Client { RestTemplate rest;
        Object load(int page) { return rest.getForObject("http://beta/items/" + (page + 1), X.class); }
        void go() { load(2); } }"#;
    assert_eq!(
        targets(&[("svc/Client.java", client)]),
        ["http://beta/items/{(page + 1)}"]
    );
}

#[test]
fn character_literals_are_text() {
    for (url, expected) in [
        (r#""http://beta" + '/' + "items""#, "http://beta/items"),
        (r#""http://beta/v" + '1' + "/i""#, "http://beta/v1/i"),
        (r#""http://beta/v" + ("2") + "/i""#, "http://beta/v2/i"),
        (
            r#""http://beta/i?q=" + '"' + "x""#,
            r#"http://beta/i?q=\"x"#,
        ),
        (r#""http://beta/i?q=" + '\'' + "x""#, r"http://beta/i?q=\'x"),
        (r#""http://beta/i?q=" + '(' + "x""#, "http://beta/i?q=(x"),
        (r#""http://beta/i?q=//x" + "/*""#, "http://beta/i?q=//x/*"),
    ] {
        assert_eq!(target("", url), [expected], "{url}");
    }
}

#[test]
fn each_variable_of_a_declaration_has_its_value() {
    for before in [
        r#"String a = "x", url = "http://beta/items";"#,
        r#"String url = "http://beta/items", a = "x";"#,
        r#"String a, url = "http://beta/items";"#,
        r#"String a = "beta", url = "http://" + a + "/items";"#,
        r#"String a = "x", url; url = "http://beta/items";"#,
    ] {
        assert_eq!(target(before, "url"), ["http://beta/items"], "{before}");
    }
}
