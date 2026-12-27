//! Texts of builders, choices and `String` methods, and whose `toString()` a call runs.
use models::MessageRole;

use crate::pipeline::{java_service_lookup::targets, literal_destinations::destinations};

const MONEY: &str = r#"package p; class Money { public String toString() { return "7"; } }"#;

/// Targets of `rest.getForObject(<url>, ..)` after the statements `before`.
fn urls(before: &str, url: &str) -> Vec<String> {
    let client = format!(
        "package p; class Client {{ RestTemplate rest; StringBuilder field = new StringBuilder(\"http://a\");
        Object load(boolean f, UUID id, Money money, List<String> ids) {{
            {before} return rest.getForObject({url}, X.class); }}
        void fix(StringBuilder b) {{ b.insert(7, \"x\"); }} }}"
    );
    targets(&[("svc/Client.java", &client), ("svc/Money.java", MONEY)])
}

fn topics(before: &str, topic: &str) -> Vec<String> {
    let code = format!(
        "package p; import org.springframework.kafka.core.KafkaTemplate;
        class Sender {{ KafkaTemplate<String, String> kafka; static final String A = \"orders\";
        void go(boolean f) {{ {before} kafka.send({topic}, \"x\"); }} }}"
    );
    let mut found = destinations(&[("svc/Sender.java", &code)], MessageRole::Producer);
    found.sort();
    found.dedup();
    found
}

#[test]
fn builder_that_grows_has_its_text() {
    for body in [
        r#"StringBuilder sb = new StringBuilder("http://beta/items");"#,
        r#"StringBuffer sb = new StringBuffer(64); sb.append("http://beta").append('/').append("items");"#,
        r#"var sb = new StringBuilder("http://beta"); sb = sb.append("/items");"#,
    ] {
        assert_eq!(urls(body, "sb.toString()"), ["http://beta/items"], "{body}");
        let url = format!("{body} String url = sb.toString();");
        assert_eq!(urls(&url, "url"), ["http://beta/items"], "{body}");
    }
    let inline = r#"new StringBuilder("http://beta").append("/items").toString()"#;
    assert_eq!(urls("", inline), ["http://beta/items"]);
}

#[test]
fn builder_that_can_change_has_no_text() {
    let new = r#"StringBuilder sb = new StringBuilder("http://decoy/items");"#;
    for change in [
        "fix(sb);",
        r#"sb.insert(7, "x");"#,
        "sb.reverse();",
        r#"StringBuilder b = sb; b.append("x");"#,
        r#"new Object() { void x() { sb.append("x"); } }.x();"#,
        r#"sb = new StringBuilder("http://decoy/items"); sb.insert(7, "x");"#,
    ] {
        for url in ["sb.toString()", r#"sb + "/a""#] {
            let found = urls(&format!("{new} {change}"), url);
            let is_wrong = found.iter().any(|url| url.contains("decoy"));
            assert!(!is_wrong, "{change} {url}: {found:?}");
        }
    }
    let field = urls("", "field.toString()");
    assert!(!field.contains(&"http://a".to_string()), "{field:?}");
}

#[test]
fn choice_has_both_values() {
    let both = ["http://a/i", "http://b/i"];
    assert_eq!(urls("", r#"f ? "http://a/i" : "http://b/i""#), both);
    assert_eq!(urls("", r#""http://" + (f ? "a" : "b") + "/i""#), both);
    let local = r#"String url = f ? "http://a/i" : "http://b/i";"#;
    assert_eq!(urls(local, "url"), both);
}

#[test]
fn string_methods_keep_the_text() {
    for url in [
        r#"String.valueOf("http://a/i")"#,
        r#"" http://a/i ".trim()"#,
        r#""http://a/i".intern()"#,
        r#""http://a/i".toString()"#,
    ] {
        assert_eq!(urls("", url), ["http://a/i"], "{url}");
    }
}

#[test]
fn wrapped_topics() {
    for topic in [
        r#"String.valueOf("orders")"#,
        r#"String.format("orders")"#,
        r#""orders".trim()"#,
        r#"f ? A : "orders""#,
        r#"new StringBuilder("ord").append("ers").toString()"#,
    ] {
        assert_eq!(topics("", topic), ["orders"], "{topic}");
    }
    let both = ["orders", "refunds"];
    assert_eq!(topics("", r#"f ? "orders" : "refunds""#), both);
    let local = r#"String topic = f ? "orders" : "refunds";"#;
    assert_eq!(topics(local, "topic"), both);
}

#[test]
fn to_string_of_the_type_of_the_receiver() {
    assert_eq!(
        urls("", r#""http://a/" + id.toString()"#),
        ["http://a/{id.toString()}"]
    );
    let local = "String key = UUID.randomUUID().toString();";
    assert_eq!(urls(local, r#""http://a/" + key"#), ["http://a/{key}"]);
    assert_eq!(
        urls("", r#""http://a/" + money.toString()"#),
        ["http://a/7"]
    );
}
