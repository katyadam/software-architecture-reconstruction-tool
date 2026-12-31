//! Calls that run for each element of a list that the code tells (#412).

use crate::pipeline::{java_service_lookup::targets, python_attributes::evaluated};

const LIST: &str = r#"private static final List<String> LIST = List.of("http://a", "http://b");"#;
const BOTH: &[&str] = &["http://a", "http://b"];

/// The targets of the calls of a class with `members` and a method that runs `body`.
fn found(members: &str, body: &str) -> Vec<String> {
    let code = format!(
        "package p; class C {{ RestTemplate rest; {members} void go(String id) {{ {body} }} }}"
    );
    let mut found = targets(&[("svc/C.java", &code)]);
    found.sort();
    found
}

#[test]
fn one_call_for_each_element() {
    for body in [
        "LIST.forEach(url -> rest.delete(url, id));",
        "LIST.forEach(url -> rest.exchange(url, HttpMethod.DELETE, null, X.class));",
        "LIST.forEach(url -> rest.delete(java.net.URI.create(url)));",
        r#"String[] all = {"http://a", "http://b"}; for (String u : all) rest.delete(u);"#,
        r#"LIST.forEach((url) -> { log.info("to {}", url); rest.delete(url); });"#,
        "LIST.forEach((String url) -> rest.delete(url));",
        "for (String url : LIST) { rest.delete(url); }",
        "for (String url : LIST) { String full = url; rest.delete(full); }",
        r#"for (String u : new String[] {"http://a", "http://b"}) rest.delete(u);"#,
        r#"Arrays.asList("http://a", "http://b").forEach(u -> rest.delete(u));"#,
        r#"String b = "http://" + "b"; List.of("http://a", b).forEach(u -> rest.delete(u));"#,
    ] {
        assert_eq!(found(LIST, body), BOTH, "{body}");
    }
}

/// Several values there would mix, or hide what is known without them.
#[test]
fn a_url_elsewhere_than_at_the_start_of_a_request_stays_unknown() {
    let members = |loops: &str| {
        format!(
            "{LIST} private void call(String url) {{ rest.delete(url); }} void run(String id) {{ {loops} }}"
        )
    };
    for each in [
        "call(url);",
        "sender.send(url, id == null);",
        r#"rest.delete("http://c/x/" + url);"#,
        r#"rest.delete(String.format("http://c/x/%s", url));"#,
        r#"rest.delete("http://c/x/{id}", url);"#,
        r#"String key = "http://c/x/" + url; rest.delete(key);"#,
        r#"String full = url; rest.delete("http://c/x/" + full);"#,
        "rest.delete(new StringBuilder().append(url).append(url).toString());",
        "var m = HttpMethod.PUT; if (id == null) { m = HttpMethod.POST; } rest.exchange(url, m, null, X.class);",
    ] {
        let of = |list: &str| {
            found(
                &members(&format!("for (String url : {list}) {{ {each} }}")),
                "",
            )
        };
        assert_eq!(of("LIST"), of("load()"), "{each}");
    }
}

#[test]
fn a_list_that_is_not_sure_gives_nothing() {
    let list = r#"List<String> urls = List.of("http://a");"#;
    for members in [
        "List<String> urls;".to_string(),
        // Another class can set it.
        list.to_string(),
        format!("private {list} void set(List<String> x) {{ urls = x; }}"),
        format!(r#"@Value("${{x}}") private {list}"#),
        format!("private final {list} void set(String x) {{ urls.set(0, x); }}"),
        format!("private final {list} void go(List<String> urls) {{ }}"),
        r#"private final List<String> urls = new ArrayList<>(List.of("http://a"));"#.to_string(),
        r#"static final String id = "http://a"; private final List<String> urls = List.of(id);"#
            .to_string(),
    ] {
        let found = found(&members, "urls.forEach(url -> rest.delete(url));");
        assert_eq!(found, ["{url}"], "{members}");
    }
    let filtered = "LIST.stream().filter(u -> u.isEmpty()).forEach(url -> rest.delete(url));";
    assert_eq!(found(LIST, filtered), ["{url}"]);
    // The others would hide the one that is not known.
    let other = r#"void set() { List<String> urls = List.of("http://a"); }"#;
    assert_eq!(
        found(other, "for (String u : urls) rest.delete(u);"),
        ["{u}"]
    );
    for unknown in ["id", "load()", "Urls.X", "x"] {
        let members = "@Value(\"${x}\") String x;";
        let body =
            format!(r#"List.of("http://a", {unknown}).forEach(host -> rest.delete(host + "/x"));"#);
        assert_eq!(found(members, &body), ["{host}/x"], "{unknown}");
    }
    for body in [
        // Only URLs: two variables with several values would mix them.
        r#"for (String p : List.of("/a", "/b")) rest.delete("http://c" + p + p);"#,
        r#"for (String p : List.of("k1", "k2")) rest.delete("http://c/" + p);"#,
        "Arrays.stream(all, 1, 2).forEach(p -> rest.delete(\"http://c/\" + p));",
    ] {
        let found = found(r#"private final String[] all = {"/a", "/b"};"#, body);
        assert_eq!(found.len(), 1, "{found:?}");
    }
    let map = r#"Map.of("http://a", "/x").forEach((host, path) -> rest.delete(host + path));"#;
    assert_eq!(found("", map), ["{host}{path}"]);
}

#[test]
fn a_url_with_the_variable_twice_mixes_no_elements() {
    for url in [
        r#"String.format("%s/x?from=%s", u, u)"#,
        r#""%s/x?from=%s".formatted(u, u)"#,
        r#"u + "/x?from=" + u"#,
    ] {
        let sent = |list: &str| {
            found(
                LIST,
                &format!("for (String u : {list}) rest.delete({url});"),
            )
        };
        assert_eq!(sent("LIST"), sent("load()"), "{url}");
    }
    let apart = r#"LIST.forEach(u -> { log.info("to " + u); rest.delete(u + "/x"); });"#;
    assert_eq!(found(LIST, apart), ["http://a/x", "http://b/x"]);
}

#[test]
fn each_loop_has_its_own_elements() {
    let two = r#"for (String u : List.of("http://a")) { rest.delete(u); } for (String u : List.of("http://b")) { rest.delete(u + "/x"); }"#;
    assert_eq!(found("", two), ["http://a", "http://b/x"]);
    let behind = r#"for (String url : LIST) { log.info(url); } rest.delete(this.url);"#;
    let members = format!(r#"{LIST} private final String url = "http://c";"#);
    assert_eq!(found(&members, behind), ["http://c"]);
}

#[test]
fn long_lists_and_nested_loops_stay_small() {
    let list = |length: usize| format!("List.of({})", vec![r#""http://a""#; length].join(", "));
    let over = |length| format!("{}.forEach(url -> rest.delete(url));", list(length));
    assert_eq!(found("", &over(32)), ["http://a"]);
    assert_eq!(found("", &over(33)), ["{url}"]);
    let start = std::time::Instant::now();
    let loops: String = (0..12)
        .map(|i| format!("for (String u{i} : LIST) "))
        .collect();
    let url: Vec<_> = (0..12).map(|i| format!("u{i}")).collect();
    let nested = format!("{loops} rest.delete({});", url.join(" + "));
    let elements: Vec<_> = (0..32).map(|i| format!("\"http://{i}/\"")).collect();
    let long = LIST.replace(r#""http://a", "http://b""#, &elements.join(", "));
    assert!(found(&long, &nested).len() <= 256);
    let many = "LIST.forEach(u -> rest.delete(u));".repeat(50);
    assert_eq!(found(&long, &many).len(), 50 * 32);
    // Each variable gets the last one twice.
    let copies: String = (0..40)
        .map(|i| format!("String c{} = c{i} + c{i}; ", i + 1))
        .collect();
    found(
        LIST,
        &format!("for (String c0 : LIST) {{ {copies} rest.delete(c40); }}"),
    );
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}

#[test]
fn a_chosen_method_keeps_its_calls() {
    let body = |list: &str| {
        format!(
            r#"HttpMethod m = id == "" ? HttpMethod.PUT : HttpMethod.POST; for (String host : {list}) rest.exchange(host + "/x", m, null, X.class);"#
        )
    };
    assert_eq!(found(LIST, &body("LIST")), found(LIST, &body("load()")));
}

#[test]
fn a_key_from_a_loop_keeps_the_exchanges() {
    let sent = |exchange: &str, list: &str| {
        let code = format!(
            r#"package p; import org.springframework.amqp.rabbit.core.RabbitTemplate;
            class S {{ RabbitTemplate rabbit; void go(int n, Object m) {{
            {exchange}
            for (String key : {list}) rabbit.convertAndSend(x, key, m); }} }}"#
        );
        let edges = evaluated(&[("svc/S.java", &code)])
            .message_edges
            .into_iter();
        let edges = edges.map(|edge| format!("{:?} {:?}", edge.exchange, edge.routing_key));
        edges.collect::<Vec<_>>()
    };
    for exchange in [
        r#"String x; if (n > 0) { x = "a"; } else { x = "b"; }"#,
        r#"String x = n > 0 ? "a" : "b";"#,
    ] {
        let unknown = sent(exchange, "load()");
        assert_eq!(unknown.len(), 2, "{unknown:?}");
        for list in [
            r#"List.of("k1", "k2")"#,
            r#"List.of("k/1", "k/2")"#,
            r#"List.of("http://k/1", "http://k/2")"#,
        ] {
            assert_eq!(sent(exchange, list), unknown, "{list}");
        }
    }
    let one = sent(r#"String x = "a";"#, r#"List.of("http://k/1")"#);
    assert_eq!(one, [r#"Some("a") Some("key")"#]);
}

#[test]
fn a_change_of_another_object_keeps_the_bindings() {
    let bound = |other: &str| {
        let code = format!(
            r#"package p; import com.rabbitmq.client.Channel; class A {{ static final String[] KEYS = {{"a", "b"}};
            void go(Channel ch) {{ for (String k : KEYS) ch.queueBind("q", "x", k); }} }} class B {{ Cache KEYS; void put() {{ {other} }} }}"#
        );
        let edges = evaluated(&[("svc/A.java", &code)]).message_edges;
        let mut keys: Vec<_> = edges.into_iter().filter_map(|e| e.routing_key).collect();
        keys.sort();
        keys
    };
    assert_eq!(bound("KEYS.set(1, 2);"), bound("KEYS.get(1);"));
}
