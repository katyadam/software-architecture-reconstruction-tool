//! Fields and parameters with `@Value` in URLs and message destinations (#298, #201).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::pass_module::PerFileModuleConsts,
    placeholders::{bind_configuration, resolve_message_edges, scopes_in_memory},
};

const CONFIG: &str = "app:\n  topic: orders\n  url: http://beta:80\n  host: beta\n  port: 80\n  dotted: shop.orders.eu\n  password: S3CRET\n  login: http://me:S3CRET@beta:80\n  signed: http://beta:80/a?token=S3CRET\n";

/// The URLs and topics that a class with the members `body` uses, a `?` after an unknown topic.
fn used(body: &str) -> Vec<String> {
    let code = format!(
        "package a;\nimport org.springframework.kafka.core.KafkaTemplate;\nclass S {{ RestTemplate rest; KafkaTemplate<String, String> kafka; {body} }}"
    );
    let files = [
        ("a/pom.xml", "<project><artifactId>a</artifactId></project>"),
        ("a/src/main/java/a/S.java", &code),
        ("a/src/main/resources/application.yml", CONFIG),
        ("a/src/test/resources/application.yml", "test: orders"),
    ]
    .map(|(path, text)| (path.to_string(), text.to_string()));
    let scopes = scopes_in_memory(&files);
    let mut records: Vec<_> = files
        .iter()
        .filter_map(|(path, text)| dispatch_syntactic(text, path).unwrap())
        .collect();
    bind_configuration(&mut records, &scopes);
    let (none, attrs) = (HashMap::new(), HashMap::new());
    let consts = PerFileModuleConsts::default();
    let mut ir = evaluate(&build_project_ir(records), &none, &attrs, &consts);
    resolve_message_edges(&mut ir, &scopes);
    let urls = ir.restcalls.into_iter().map(|call| call.target_uri);
    let topics = ir.message_edges.into_iter().map(|edge| {
        let known = if edge.unresolved.is_empty() { "" } else { "?" };
        format!("{}{known}", edge.destination)
    });
    urls.chain(topics).collect()
}

fn get(url: &str) -> String {
    format!("void go() {{ rest.getForObject({url}, X.class); }}")
}

#[test]
fn urls_from_settings() {
    let known = "http://beta:80/items";
    let field = |text: &str| format!("@Value(\"{text}\") private String base; ");
    let with_field = |text: &str| field(text) + &get("base + \"/items\"");
    let constructor = |body: &str| {
        format!(
            "String base; S(@Value(\"${{app.host}}\") String h, @Value(\"${{app.port}}\") int p) {{ {body} }} {}",
            get("base + \"/items\"")
        )
    };
    for (body, expected) in [
        (with_field("${app.url}"), known),
        (with_field("${app.url:http://x}"), known),
        (with_field("${no:http://beta:80}"), known),
        (with_field("http://${app.host}:${app.port}"), known),
        (constructor("this.base = \"http://\" + h + \":\" + p;"), known),
        (constructor("base = \"http://\" + h + \":\" + p;"), known),
        (
            field("http://${app.host}/items/{id}") + &get("base"),
            "http://beta/items/{id}",
        ),
        (
            constructor("base = \"http://\" + h + \":\" + p;")
                + " String page(String base, String h) { base = base + 1; h = base; return h; }",
            known,
        ),
        (with_field("${app.login}"), known),
        // Not sure, not known, or secret.
        (with_field("${app.password}"), "{base}/items"),
        (with_field("${app.password:http://beta:80}"), "{base}/items"),
        (with_field("${app.signed}"), "http://beta:80/a?token=/items"),
        (with_field("http://me:pa/S3CRET@${app.host}"), "{base}/items"),
        (with_field("me:S3CRET@${app.host}"), "beta/items"),
        (constructor("if (p > 1) { base = h; }"), "{base}/items"),
        (constructor("base = h.trim();"), "{base}/items"),
        (constructor("h = \"x\"; base = h;"), "{base}/items"),
        (constructor("base = p + p;"), "{base}/items"),
        (constructor("other.base = h;"), "{base}/items"),
        (constructor("base = h; base = \"x\" + h;"), "{base}/items"),
        (constructor("String base; base = h;"), "{base}/items"),
        (with_field("${no}"), "{base}/items"),
        (with_field("#{'${app.url}'}"), "{base}/items"),
        (with_field("${no:http://localhost:80}"), "{base}/items"),
        (with_field("${no:https://api.example.com}"), "{base}/items"),
        (
            field("${app.url}") + "void set(String s) { base = s; } " + &get("base + \"/items\""),
            "{base}/items",
        ),
        (
            field("${app.url}")
                + "void go(String base) { rest.getForObject(base + \"/items\", X.class); }",
            "{base}/items",
        ),
        // A flag does not decide on the branch.
        (
            "@Value(\"${no:false}\") boolean f; void go() { String u = \"http://a/\"; if (f) { u = \"http://b/\"; } rest.getForObject(u, X.class); }".to_string(),
            "http://a/ http://b/",
        ),
    ] {
        let mut found = used(&body);
        found.sort();
        assert_eq!(found.join(" "), expected, "{body}");
    }
}

#[test]
fn topics_from_settings() {
    let field = "@Value(\"${app.topic}\") String topic; ";
    let send = |topic: &str| format!("void go(String m) {{ kafka.send({topic}, m); }}");
    for (body, expected) in [
        (field.to_string() + &send("topic"), "orders"),
        (field.to_string() + &send("this.topic"), "orders"),
        (field.to_string() + &send("topic + \".x\""), "orders.x"),
        (
            field.to_string() + "String t() { return topic; } " + &send("t()"),
            "orders",
        ),
        (
            "void go(@Value(\"${app.topic}\") String t, String m) { kafka.send(t, m); }".into(),
            "orders",
        ),
        (
            field.replace("topic}", "dotted}")
                + "void emit(String x, String m) { kafka.send(x, m); } void go(String m) { emit(topic, m); }",
            "shop.orders.eu",
        ),
        (
            field.replace("app.topic", "app.password:S3CRET") + &send("topic"),
            "${app.password}?",
        ),
        // The parameter, not the field.
        (
            field.replace("app.topic", "no")
                + "void emit(String topic, String m) { kafka.send(topic, m); } void go(String m) { emit(\"other\", m); }",
            "other",
        ),
        (field.replace("app.topic", "no") + &send("topic"), "${no}?"),
        (
            field.replace("app.topic", "test") + &send("topic"),
            "${test}?",
        ),
        (
            "@Value(\"${app.topic:#{null}}\") String topic; ".to_string() + &send("topic"),
            "orders",
        ),
        (
            "Runner r(@Value(\"${app.topic}\") String t) { return new Runner() { public void run(String m) { kafka.send(t, m); } }; }".into(),
            "orders",
        ),
        (
            "record P(KafkaTemplate<String, String> kafka, @Value(\"${app.topic}\") String t) { void go(String m) { kafka.send(t, m); } }".into(),
            "orders",
        ),
        (
            "List<String> all; S(@Value(\"${app.topic}\") List<String> all) { this.all = all; } void go(KafkaConsumer<String, String> c) { c.subscribe(all); }".into(),
            "orders",
        ),
        // Two classes with different settings of the name.
        (
            field.to_string()
                + &send("topic")
                + " static class T { @Value(\"${no}\") String topic; }",
            "orders",
        ),
    ] {
        assert_eq!(used(&body).join(" "), expected, "{body}");
    }
}

#[test]
fn stream_chain_reads_a_parameter() {
    let body = "KStream<String, String> s(StreamsBuilder builder, @Value(\"${app.topic}\") String out) { return builder.stream(\"in\").mapValues(v -> v).to(out); } org.apache.kafka.streams.KafkaStreams k;";
    assert!(
        used(body).contains(&"orders".to_string()),
        "{:?}",
        used(body)
    );
}
