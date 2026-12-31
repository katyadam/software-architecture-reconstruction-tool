//! `switch` values, variables of anonymous classes, assignments in a call, URI builders and topic
//! helpers (#247, #255, #285, #300).
use models::MessageRole;

use crate::pipeline::{java_service_lookup::targets, literal_destinations::destinations};

const X: &str = r#""http://a/i""#;
const D: &str = r#""http://decoy/i""#;

/// Targets of the REST calls that `body` makes.
fn urls(body: &str) -> Vec<String> {
    let client = format!(
        "package p; import java.net.*; class Client {{ RestTemplate rest;
        String find(int n) {{ return {X}; }} String host() {{ return \"http://a\"; }}
        void load(int n, String id) {{ {body} }} }}"
    );
    let base = r#"package p; class Base { protected String url = System.getenv("U"); }"#;
    targets(&[("svc/Client.java", &client), ("svc/Base.java", base)])
}

fn url(value: &str) -> Vec<String> {
    let local = urls(&format!(
        "String url = {value}; rest.getForObject(url, X.class);"
    ));
    let inline = urls(&format!("rest.getForObject({value}, X.class);"));
    assert_eq!(inline, local, "{value}");
    inline
}

/// Topics that a message goes to; `T.name()` has the code `helper`.
fn topics(import: &str, topic: &str, helper: &str) -> Vec<String> {
    let sender = format!(
        "package p; import org.springframework.kafka.core.KafkaTemplate; {import}
        class Sender {{ KafkaTemplate<String, String> kafka;
        void go(int n) {{ kafka.send({topic}, \"x\"); }}
        String own(int n) {{ {helper} }} }}"
    );
    let names = "package a; public class T { public static String name() { return \"orders\"; } }";
    let other = names.replace("T ", "Other ").replace("orders", "decoy");
    let files = [
        ("svc/Sender.java", sender.as_str()),
        ("svc/T.java", names),
        ("svc/Other.java", &other),
    ];
    let mut found = destinations(&files, MessageRole::Producer);
    found.sort();
    found.dedup();
    found
}

#[test]
fn switch_has_the_values_of_its_cases() {
    let both = ["http://a/i", "http://b/i"];
    for cases in [
        r#"case 1 -> "http://a/i"; default -> "http://b/i";"#,
        r#"case 1 -> { log(); yield "http://a/i"; } default -> { yield "http://b/i"; }"#,
        r#"case 1: yield "http://a/i"; default: yield "http://b/i";"#,
        r#"case 1 -> { if (n > 0) { yield "http://a/i"; } yield "http://b/i"; } default -> null;"#,
        r#"case 1 -> { switch (id) { case "x": yield "http://a/i"; default: yield "http://b/i"; } }
           default -> throw new E("http://decoy/i");"#,
        r#"case 1 -> { String s = switch (id) { default -> { yield "http://decoy/i"; } };
           yield "http://a/i"; } default -> "http://b/i";"#,
    ] {
        let mut found = url(&format!("switch (n) {{ {cases} }}"));
        found.sort();
        assert_eq!(found, both, "{cases}");
    }
    let topic = r#"switch (n) { case 1 -> "a"; default -> "b"; }"#;
    assert_eq!(topics("", topic, "").len(), 2);
}

/// The call in an anonymous class behind `before`, with `members` and `inner` before it.
fn anonymous(before: &str, class: &str, members: &str, inner: &str) -> Vec<String> {
    urls(&format!(
        "{before} new {class}() {{ {members} public void run() {{
        {inner} rest.getForObject(url, X.class); }} }}.run();"
    ))
}

#[test]
fn anonymous_class_reads_the_variables_around_it() {
    let known = format!("final String url = {X};");
    assert_eq!(anonymous(&known, "Runnable", "", ""), ["http://a/i"]);
    let hidden = format!("final String url = {D};");
    for (class, members, inner) in [
        ("Runnable", "String url = make();", ""),
        ("Runnable", "", "String url = make();"),
        ("Base", "", ""),
    ] {
        let found = anonymous(&hidden, class, members, inner);
        assert!(!found[0].contains("decoy"), "{class}: {found:?}");
    }
    // Two equal methods in one method.
    let run = "new Runnable() { public void run() { rest.getForObject(url, X.class); } }.run();";
    let twice = urls(&format!(
        "if (n > 0) {{ {known} {run} }} else {{ {hidden} {run} }}"
    ));
    assert_eq!(twice, ["http://a/i", "http://decoy/i"]);
}

#[test]
fn assignment_has_the_assigned_value() {
    let old = format!("String url = {D}; rest.getForObject(url = {X}, X.class);");
    assert_eq!(urls(&old), ["http://a/i"]);
    let kept = r#"String url = "http://a"; String full = (url = url + "/i");
        rest.getForObject(full, X.class);"#;
    assert!(!urls(kept).contains(&"http://a/i/i".to_string()));
    let own = r#"String url = "http://a"; rest.getForObject(url = url + "/i", X.class);"#;
    assert_eq!(urls(own), ["http://a/i"]);
}

#[test]
fn addresses_and_builders_have_their_text() {
    for value in [
        "URI.create(find(n))",
        "new URI(find(n)).toString()",
        "new URL(host() + \"/i\").toURI()",
        "host().concat(\"/i\")",
        "\"http://a\".concat(\"/i\")",
        "UriComponentsBuilder.fromHttpUrl(find(n)).build().toUri()",
        "UriComponentsBuilder.fromUriString(host()).path(\"/i\").toUriString()",
        "UriComponentsBuilder.fromHttpUrl(host()).path(\"/i\").queryParam(\"q\", n).encode().toUriString()",
        "UriComponentsBuilder.fromHttpUrl(host()).pathSegment(\"i\").toUriString()",
        "UriComponentsBuilder.newInstance().scheme(\"http\").host(\"a\").path(\"/i\").toUriString()",
    ] {
        assert_eq!(url(value), ["http://a/i"], "{value}");
    }
    for value in [
        r#"UriComponentsBuilder.fromHttpUrl("http://decoy/i").host("a").toUriString()"#,
        r#"URI.create("http://decoy/i").resolve("http://a/i")"#,
        r#"UriComponentsBuilder.fromUriString("http://decoy/i?a=b").pathSegment("c").toUriString()"#,
    ] {
        let found = urls(&format!(
            "URI url = {value}; rest.getForObject(url, X.class);"
        ));
        assert!(!found[0].contains("decoy"), "{value}: {found:?}");
    }
    for path in [r#""i""#, r#""items/" + id"#] {
        let glued = format!(
            "String url = UriComponentsBuilder.fromHttpUrl(\"http://a\").path({path}).toUriString();"
        );
        let found = urls(&format!("{glued} rest.getForObject(url, X.class);"));
        assert!(!found[0].contains("ai"), "{found:?}");
    }
    let late = r#"URI u = null; try { u = new URI("http://decoy/i"); } catch (E e) { }
        URI url = u.resolve("/j"); rest.getForObject(url, X.class);"#;
    assert!(!urls(late)[0].contains("decoy"));
    let part = r#"URI u = URI.create("http://decoy/i"); rest.getForObject("http://a" + u.getPath(), X.class);"#;
    assert!(!urls(part)[0].contains("decoy"));
}

#[test]
fn text_of_a_string_variable() {
    let call = "rest.getForObject(url.toString(), X.class);";
    assert_eq!(urls(&format!("String url = {X}; {call}")), ["http://a/i"]);
    let field = format!("Money url = new Money({X}); {call}");
    assert_ne!(urls(&field), ["http://a/i"]);
}

#[test]
fn topic_helpers() {
    let orders = ["orders"];
    let import = "import static a.T.name;";
    assert_eq!(topics(import, "name()", ""), orders);
    assert_ne!(topics("import a.T;", "name()", ""), orders);
    let both = "import static a.Other.*; import static a.T.name;";
    assert_eq!(topics(both, "name()", ""), orders);
    let null = r#"if (n > 0) { return "orders"; } return null;"#;
    assert_eq!(topics("", "own(n)", null), orders);
    let unknown = r#"if (n > 0) { return "orders"; } return System.getenv("T");"#;
    assert_ne!(topics("", "own(n)", unknown), orders);
}
