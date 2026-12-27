//! Texts of builders, choices and `String` methods, and whose `toString()` a call runs.
use models::MessageRole;

use crate::pipeline::{java_service_lookup::targets, literal_destinations::destinations};

const MONEY: &str = r#"package p; class Money { public String toString() { return "7"; } }"#;

/// Targets of `rest.getForObject(<url>, ..)` after the statements `before`.
fn urls(before: &str, url: &str) -> Vec<String> {
    let client = format!(
        "package p; class Client {{ RestTemplate rest; Money owned; lib.Other other;
        static final String BASE = \"http://a/i\"; String own() {{ return \"http://a/i\"; }}
        StringBuilder made() {{ return new StringBuilder(\"http://beta\"); }}
        StringBuilder field = new StringBuilder(\"http://a\");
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
        r#"var sb = new StringBuilder("http://").append("beta"); sb.append("/items");"#,
        r#"var sb = new StringBuilder("http://beta/items"); new A() { public void x() { } };"#,
    ] {
        assert_eq!(urls(body, "sb.toString()"), ["http://beta/items"], "{body}");
        let url = format!("{body} String url = sb.toString();");
        assert_eq!(urls(&url, "url"), ["http://beta/items"], "{body}");
    }
    let helper = r#"String url = made().append("/items").toString();"#;
    assert_eq!(urls(helper, "url"), ["http://beta/items"]);
    let last = r#"sb.append("/").append(id.version()).toString()"#;
    let found = urls(r#"var sb = new StringBuilder("http://beta");"#, last);
    assert!(found[0].starts_with("http://beta/{"), "{found:?}");
    let inline = r#"new StringBuilder("http://beta").append("/items").toString()"#;
    assert_eq!(urls("", inline), ["http://beta/items"]);
}

#[test]
fn builder_that_can_change_has_no_text() {
    let new = r#"StringBuilder sb = new StringBuilder("http://decoy/items");"#;
    for change in [
        "fix(sb);",
        r#"sb = new StringBuilder("http://decoy").append("/items"); fix(sb);"#,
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
    assert_eq!(urls("", r#"f ? own() : "http://b/i""#), both);
    assert_eq!(urls("", "f ? null : BASE"), ["http://a/i"]);
    let nested = r#"f ? BASE : f ? "http://b/i" : "http://c/i""#;
    assert_eq!(urls("", nested), ["http://a/i", "http://b/i", "http://c/i"]);
    let foreign = urls("", r#"f ? other.toString() : "http://b/i""#);
    assert!(!foreign.contains(&"7".to_string()), "{foreign:?}");
}

#[test]
fn choices_in_a_row_stay_small() {
    let line = r#"url = f ? url + "&a=1" : url;"#;
    let body = format!(r#"String url = "http://a/i"; {}"#, line.repeat(40));
    assert!(!urls(&body, "url").is_empty());
}

#[test]
fn numbers_are_not_joined_as_text() {
    for sum in ["String.valueOf(1 + 2)", "((f ? 1 : 2) + 3)"] {
        let found = urls("", &format!(r#""http://a/" + {sum}"#));
        assert!(found[0].starts_with("http://a/{"), "{sum}: {found:?}");
    }
    let found = urls(
        r#"var sb = new StringBuilder("http://a/"); sb.append(1 + 2);"#,
        "sb.toString()",
    );
    assert!(!found[0].contains("12"), "{found:?}");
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
    let all = ["orders", "refunds", "returns"];
    assert_eq!(
        topics("", r#"f ? "orders" : f ? "refunds" : "returns""#),
        all
    );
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
    let own_field = r#""http://a/" + owned.toString()"#;
    assert_eq!(urls("", own_field), ["http://a/7"]);
    let local = "String key = UUID.randomUUID().toString();";
    assert_eq!(urls(local, r#""http://a/" + key"#), ["http://a/{key}"]);
    assert_eq!(
        urls("", r#""http://a/" + money.toString()"#),
        ["http://a/7"]
    );
}

#[test]
fn queue_of_the_default_exchange() {
    let code = r#"package p; import com.rabbitmq.client.Channel;
        class Sender { void go(Channel channel, boolean f, byte[] m) {
            channel.basicPublish("", f ? "orders" : "refunds", null, m); } }"#;
    let found = destinations(&[("svc/Sender.java", code)], MessageRole::Producer);
    assert_eq!(found, ["orders", "refunds"]);
}
