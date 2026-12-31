//! The base url of Spring's `WebClient`, `RestClient` and `RestTemplate` in front of a request.
use crate::pipeline::java_service_lookup::targets;

const GET: &str = r#".get().uri("/items").retrieve();"#;

/// Targets of the REST calls of a class with `fields` and the method body `code`, for `WebClient`;
/// asserts that `RestClient` gives the same.
fn found(fields: &str, code: &str) -> Vec<String> {
    let [web, rest] = ["WebClient", "RestClient"].map(|class| {
        let code = format!("import org.springframework.web.client.*; class A {{ {fields} void go(String id) {{ {code} }} }}");
        targets(&[("svc/A.java", &code.replace("Client", class))])
    });
    assert_eq!(web, rest, "{fields} {code}");
    web
}

#[test]
fn base_of_a_client() {
    let field = r#"final Client c = Client.create("http://beta");"#;
    let built = r#"Client c; A(Client.Builder b) { this.c = b.defaultHeader("a", "b").baseUrl("http://beta").build(); }"#;
    let call = format!("c{GET}");
    for (fields, code) in [
        (field, call.clone()),
        (field, format!("this.c{GET}")),
        (built, call.clone()),
        ("", format!(r#"Client.create("http://beta"){GET}"#)),
        (
            "",
            format!(r#"Client c = Client.create("http://beta"); {call}"#),
        ),
        (
            "",
            format!(
                r#"Client.Builder b = Client.builder(); b.baseUrl("http://beta"); b.build(){GET}"#
            ),
        ),
        (
            field,
            format!(r#"c.mutate().defaultHeader("a", "b").build(){GET}"#),
        ),
        (
            "Client c;",
            format!(r#"c.mutate().baseUrl("http://beta").build(){GET}"#),
        ),
        (
            r#"final Client c = Client.create("http://other");"#,
            r#"c.get().uri("http://beta/items");"#.into(),
        ),
        (
            r#"Client.Builder b = Client.builder().baseUrl("http://beta");"#,
            format!(r#"Client c = b.filter(id).build(); {call}"#),
        ),
        (field, r#"c.get( ).uri("/items");"#.into()),
        (field, r#"c.method(HttpMethod.GET).uri("items");"#.into()),
    ] {
        assert_eq!(
            found(fields, &code),
            ["http://beta/items"],
            "{fields} {code}"
        );
    }
}

#[test]
fn path_alone_without_a_known_base() {
    let call = format!("c{GET}");
    for fields in [
        "Client c = Client.create();",
        "Client c = Client.create(System.getProperty(\"x\"));",
        r#"Client c = Client.create("http://localhost:8080");"#,
        r#"Client c = Client.create("http://beta"); void set(Client c) { this.c = c; }"#,
        "Client c; A(Client c) { this.c = c; }",
    ] {
        assert_eq!(found(fields, &call), ["/items"], "{fields}");
    }
}

#[test]
fn each_client_has_its_own_base() {
    let fields = r#"Client c; Client d; A(Client.Builder b) {
        this.c = b.baseUrl("http://beta").build(); this.d = b.baseUrl("http://gamma").build(); }"#;
    let code = format!("c{GET} d{GET}");
    assert_eq!(
        found(fields, &code),
        ["http://beta/items", "http://gamma/items"]
    );
}

#[test]
fn other_types_are_no_clients() {
    let code = |import: &str| {
        format!(
            r#"import {import}; class A {{ RestClient c; void go() {{ c.get().uri("/items"); }} }}"#
        )
    };
    let own = "package p; class RestClient { }";
    let elastic = code("org.elasticsearch.client.RestClient");
    assert!(targets(&[("svc/A.java", &elastic)]).is_empty());
    assert!(targets(&[("svc/A.java", &code("org.elasticsearch.client.*"))]).is_empty());
    let project = code("p.RestClient");
    assert!(targets(&[("svc/A.java", &project), ("svc/RestClient.java", own)]).is_empty());
    let spring = code("org.springframework.web.client.RestClient");
    assert_eq!(targets(&[("svc/A.java", &spring)]), ["/items"]);
}

#[test]
fn result_of_a_request_or_another_builder_is_no_base() {
    for value in [
        r#"c.get().uri("http://a/x").retrieve().block()"#,
        r#"this.d.get().uri("http://a/x").retrieve().block()"#,
        r#"WebClient.create("http://decoy").get().uri("http://a/x").retrieve().block()"#,
        r#"Urls.builder().baseUrl("http://decoy").path("/x").build()"#,
    ] {
        let code = format!(
            r#"class A {{ RestTemplate rest; WebClient d = WebClient.create("http://decoy"); void go() {{ WebClient c = WebClient.create("http://decoy"); String s = {value}; rest.getForObject(s + "/items", X.class); }} }}"#
        );
        let got = targets(&[("svc/A.java", &code)]);
        assert!(
            got.iter().all(|uri| !uri.contains("decoy")),
            "{value}: {got:?}"
        );
    }
}

#[test]
fn a_helper_named_like_a_builder_call_still_runs() {
    let code = r#"class A { WebClient c; RestTemplate rest; Links links;
        void go() { String u = links.build("/items"); rest.getForObject(u, X.class); } }
        class Links { String build(String p) { return "http://beta" + p; } }"#;
    assert_eq!(targets(&[("svc/A.java", code)]), ["http://beta/items"]);
    let code = r#"class A { void go(F x) { WebClient.Builder b = WebClient.builder().baseUrl("http://beta");
        WebClient c = b.filter(x).build(); c.get().uri("/items"); } }
        class Tool { String build() { return "http://decoy"; } }"#;
    assert_eq!(targets(&[("svc/A.java", code)]), ["http://beta/items"]);
}

#[test]
fn a_choice_or_an_unknown_call_as_base() {
    let choice = r#"Client.builder().baseUrl(f ? "http://beta" : "http://gamma").build()"#;
    let got = found("boolean f;", &format!("{choice}{GET}"));
    assert_eq!(got, ["http://beta/items", "http://gamma/items"]);
    let open = r#"Client.builder().baseUrl(env.getProperty("u", "http://beta")).build()"#;
    assert_eq!(found("Env env;", &format!("{open}{GET}")), ["/items"]);
    let client = r#"final Client c = Client.create("http://beta");"#;
    assert_eq!(found(client, "c.get().uri(url);"), ["{url}"]);
}

#[test]
fn helpers_of_the_project_still_run() {
    let urls = r#"class Urls { String baseUrl(String s) { return "http://" + s; } }"#;
    let own =
        r#"class ORestTemplate extends RestTemplate { String base() { return "http://beta"; } }"#;
    for (code, other) in [
        (
            r#"RestTemplate r; Urls urls; void go() { r.getForObject(urls.baseUrl("beta") + "/items", X.class); }"#,
            urls,
        ),
        (
            r#"WebClient c; Urls urls; void go() { c.get().uri(urls.baseUrl("beta") + "/items"); }"#,
            urls,
        ),
        (
            r#"ORestTemplate r; void go() { String b = r.base(); r.getForObject(b + "/items", X.class); }"#,
            own,
        ),
    ] {
        let code = format!("class A {{ {code} }} {other}");
        assert_eq!(
            targets(&[("svc/A.java", &code)]),
            ["http://beta/items"],
            "{code}"
        );
    }
}

#[test]
fn a_changed_builder_and_a_client_without_base() {
    let builder = r#"Client.Builder b = Client.builder().baseUrl("http://beta");"#;
    let changed = r#"Client g = b.baseUrl("http://gamma").build();"#;
    let copied = r#"Client g = b.clone().baseUrl("http://gamma").build();"#;
    for (code, target) in [
        (changed, "http://gamma/items"),
        (copied, "http://beta/items"),
    ] {
        assert_eq!(
            found("", &format!("{builder} {code} b.build(){GET}")),
            [target]
        );
    }
    let decoy = r#"static class Tool { String build() { return "http://decoy"; } }"#;
    let code = format!("Client c = Client.builder().build(); c{GET}");
    assert_eq!(found(decoy, &code), ["/items"]);
    let local = r#"Client.builder().baseUrl(f ? "http://localhost" : "http://beta").build()"#;
    assert_eq!(
        found("boolean f;", &format!("{local}{GET}")),
        ["http://beta/items"]
    );
}
