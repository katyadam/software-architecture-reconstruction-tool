//! The url of a request of Spring's clients as a lambda: `uri(b -> b.path("/items").build())`.
use crate::pipeline::java_service_lookup::targets;

const FIELDS: &str = r#"final WebClient c = WebClient.create("http://beta/api");"#;

/// The target of `c.delete().uri(url)` in a class with `fields`.
fn target(fields: &str, url: &str) -> String {
    let code = format!(
        "import org.springframework.web.client.*; class A {{ {fields} void go(String id) {{ c.delete().uri({url}); }} }}"
    );
    targets(&[("svc/A.java", &code)]).remove(0)
}

#[test]
fn path_on_the_base_url() {
    for (url, expected) in [
        (r#"b -> b.path("/items").build()"#, "/items"),
        (
            r#"b -> b.path("/items").queryParam("q", id).replaceQueryParam("a").build()"#,
            "/items",
        ),
        (r#"b -> b.path("/items/{x}").build(id)"#, "/items/{x}"),
        (
            r#"b -> b.path("/items").path("/").path(id).build()"#,
            "/items/{id}",
        ),
        (r#"b -> b.pathSegment("items", id).build()"#, "/items/{id}"),
        (
            r#"b -> b.pathSegment("items").path("all").build()"#,
            "/items/all",
        ),
        (r#"(b) -> { return b.path("/items").build(); }"#, "/items"),
        (
            r#"(final UriBuilder b) -> b.path("/items").build()"#,
            "/items",
        ),
    ] {
        let expected = format!("http://beta/api{expected}");
        assert_eq!(target(FIELDS, url), expected, "{url}");
    }
    // An unknown start is no full url.
    let unknown = target(FIELDS, r#"b -> b.path(id).path("/x").build()"#);
    assert_eq!(unknown, "http://beta/api/{id}/x");
    let open = target("WebClient c;", r#"b -> b.path("/items").build()"#);
    assert_eq!(open, "/items");
}

#[test]
fn host_of_the_lambda_wins() {
    for (url, expected) in [
        (
            r#"b -> b.scheme("http").host("shop").port(81).path("/items").build()"#,
            "http://shop:81/api/items",
        ),
        (
            r#"b -> b.path("/items").host("shop").build()"#,
            "http://shop/api/items",
        ),
        (r#"b -> b.host(id).pathSegment("items").build()"#, "/items"),
        (
            r#"b -> b.port(81).path("/items").build()"#,
            "http://beta:81/api/items",
        ),
        (
            r#"b -> b.path("/no").replacePath("/items").build()"#,
            "http://beta/items",
        ),
    ] {
        assert_eq!(target(FIELDS, url), expected, "{url}");
    }
}

#[test]
fn other_lambdas_are_not_read() {
    for url in [
        r#"b -> other.path("/items").build()"#,
        r#"b -> b.path("/items").shop("a").build()"#,
        r#"b -> b.replacePath(null).path("/items").build()"#,
        r#"b -> { b.path("/items"); return b.build(); }"#,
        "A::items",
    ] {
        assert!(!target(FIELDS, url).contains("beta"), "{url}");
    }
}
