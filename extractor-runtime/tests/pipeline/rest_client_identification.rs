//! REST client libraries (Java: RestTemplate, WebClient, OpenFeign; Python: urllib) end to end:
//! Pass 1 + Pass 2 identification + Pass 3 URL evaluation.
use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use java_extractor::extraction::extract_syntactic as java_extract;
use models::HttpMethod::{self, *};

/// (method, evaluated target) of every REST call found in `code`.
fn rest_calls(code: &str) -> Vec<(HttpMethod, String)> {
    let record = java_extract(code, "svc/Client.java").expect("Java extraction should succeed");
    let ir = build_project_ir(vec![record]);
    evaluate(
        &ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    )
    .restcalls
    .into_iter()
    .map(|rc| (rc.http_method, rc.target_uri))
    .collect()
}

/// `body` inside a class with field `<field_type> <field>`.
fn in_class(field_type: &str, field: &str, body: &str) -> String {
    format!(
        "package p;\npublic class Client {{\n    private {field_type} {field};\n    public Object call(String id, String url, Object body) {{\n        {body}\n    }}\n}}\n"
    )
}

fn one(method: HttpMethod, target: &str) -> Vec<(HttpMethod, String)> {
    vec![(method, target.to_string())]
}

// --- RestTemplate (java-resttemplate-calls) ---

#[test]
fn resttemplate_get_for_object_concatenated_url() {
    let code = in_class(
        "RestTemplate",
        "restTemplate",
        r#"return restTemplate.getForObject("http://ratings-data-service/ratingsdata/user/" + id, UserRating.class);"#,
    );
    assert_eq!(
        rest_calls(&code),
        one(GET, "http://ratings-data-service/ratingsdata/user/{id}")
    );
}

#[test]
fn resttemplate_post_for_entity() {
    let code = in_class(
        "RestTemplate",
        "restTemplate",
        r#"return restTemplate.postForEntity("http://orders/api", body, Void.class);"#,
    );
    assert_eq!(rest_calls(&code), one(POST, "http://orders/api"));
}

#[test]
fn resttemplate_verb_from_name_not_arguments() {
    let code = in_class(
        "RestTemplate",
        "restTemplate",
        r#"return restTemplate.getForObject("http://orders/x", OrderPost.class);"#,
    );
    assert_eq!(rest_calls(&code), one(GET, "http://orders/x"));
}

#[test]
fn resttemplate_put_delete_patch() {
    for (call, method) in [
        (r#"restTemplate.put("http://a/b", body); return null;"#, PUT),
        (r#"restTemplate.delete("http://a/b"); return null;"#, DELETE),
        (
            r#"return restTemplate.patchForObject("http://a/b", body, X.class);"#,
            PATCH,
        ),
    ] {
        let code = in_class("RestTemplate", "restTemplate", call);
        assert_eq!(rest_calls(&code), one(method, "http://a/b"), "{call}");
    }
}

#[test]
fn resttemplate_subclass_receiver() {
    let code = in_class(
        "OAuth2RestTemplate",
        "restTemplate",
        r#"return restTemplate.getForEntity("http://a/b", X.class);"#,
    );
    assert_eq!(rest_calls(&code), one(GET, "http://a/b"));
}

#[test]
fn test_rest_template_is_not_a_call() {
    let code = in_class(
        "TestRestTemplate",
        "restTemplate",
        r#"return restTemplate.getForObject("http://localhost/api", X.class);"#,
    );
    assert_eq!(rest_calls(&code), vec![]);
}

#[test]
fn resttemplate_chained_result_is_one_call() {
    let code = in_class(
        "RestTemplate",
        "restTemplate",
        r#"return restTemplate.getForEntity("http://a/b", X.class).getBody();"#,
    );
    assert_eq!(rest_calls(&code), one(GET, "http://a/b"));
}

#[test]
fn unrelated_receiver_is_not_a_call() {
    let cache = in_class(
        "Map",
        "cache",
        r#"cache.put("http://a/b", body); return cache.get("http://a/b");"#,
    );
    assert_eq!(rest_calls(&cache), vec![]);
}

#[test]
fn resttemplate_exchange_unchanged() {
    let code = in_class(
        "RestTemplate",
        "restTemplate",
        r#"return restTemplate.exchange("http://ts-order-service:12031/api/v1/orders", HttpMethod.POST, body, String.class);"#,
    );
    assert_eq!(
        rest_calls(&code),
        one(POST, "http://ts-order-service:12031/api/v1/orders")
    );
}

// --- WebClient (java-webclient-calls) ---

#[test]
fn webclient_built_client_literal_with_template_variable() {
    let code = in_class(
        "WebClient.Builder",
        "webClientBuilder",
        r#"return webClientBuilder.build().get().uri("http://customers-service/owners/{ownerId}", id).retrieve().bodyToMono(Owner.class);"#,
    );
    assert_eq!(
        rest_calls(&code),
        one(GET, "http://customers-service/owners/{ownerId}")
    );
}

#[test]
fn webclient_chain_split_over_lines() {
    let code = in_class(
        "WebClient.Builder",
        "webClientBuilder",
        "return webClientBuilder.build()\n            .get()\n            .uri(\"http://visits-service/\" + \"pets/visits?petId={petId}\", id)\n            .retrieve();",
    );
    assert_eq!(
        rest_calls(&code),
        one(GET, "http://visits-service/pets/visits?petId={petId}")
    );
}

#[test]
fn webclient_post_concatenated_url() {
    let code = in_class(
        "WebClient",
        "webClient",
        r#"return webClient.post().uri("http://movies/" + id).retrieve();"#,
    );
    assert_eq!(rest_calls(&code), one(POST, "http://movies/{id}"));
}

#[test]
fn webtestclient_is_not_a_call() {
    let code = in_class(
        "WebTestClient",
        "client",
        r#"return client.get().uri("/api/gateway/owners/1").exchange();"#,
    );
    assert_eq!(rest_calls(&code), vec![]);
}

// --- OpenFeign (java-feign-calls) ---

#[test]
fn feign_named_client_get_mapping() {
    let code = r#"
package p;
@FeignClient(name = "account-service")
public interface AccountClient {
    @GetMapping("/accounts/{name}")
    Account get(@PathVariable("name") String name);
}
"#;
    assert_eq!(
        rest_calls(code),
        one(GET, "http://account-service/accounts/{name}")
    );
}

#[test]
fn feign_request_mapping_with_method() {
    let code = r#"
package p;
@FeignClient(name = "account-service")
public interface AccountServiceClient {
	@RequestMapping(method = RequestMethod.GET, value = "/accounts/{accountName}", consumes = MediaType.APPLICATION_JSON_UTF8_VALUE)
	String getAccount(@PathVariable("accountName") String accountName);
}
"#;
    assert_eq!(
        rest_calls(code),
        one(GET, "http://account-service/accounts/{accountName}")
    );
}

/// Client and server share a contract of constants; both sides must read the same path.
#[test]
fn feign_mapping_from_constants() {
    let client = |mapping: &str| {
        format!(
            r#"
package p;
@FeignClient("store") @RequestMapping(Client.BASE)
public interface Client {{
    String BASE = "/api";
    String ITEM = "items";
    @GetMapping({mapping}) String get();
}}
"#
        )
    };
    for mapping in ["ITEM", "Client.ITEM"] {
        assert_eq!(
            rest_calls(&client(mapping)),
            one(GET, "http://store/api/items")
        );
    }
    // Unresolved: the text stays, as in the endpoint of the server.
    assert_eq!(
        rest_calls(&client("Lib.ITEM")),
        one(GET, "http://store/Client.BASE/Lib.ITEM")
    );
}

#[test]
fn feign_path_prefix_and_post() {
    let code = r#"
package p;
@FeignClient(name = "store", path = "/api")
public interface StoreClient {
    @PostMapping("/orders")
    void create(Order order);
}
"#;
    assert_eq!(rest_calls(code), one(POST, "http://store/api/orders"));
}

#[test]
fn feign_methods_are_not_endpoints() {
    let code = r#"
package p;
@FeignClient("user-service")
public interface UserClient {
    @GetMapping("/users")
    List<User> all();
}
"#;
    let record = java_extract(code, "svc/UserClient.java").expect("Java extraction should succeed");
    assert!(record.endpoints.is_empty(), "{:?}", record.endpoints);
    assert_eq!(rest_calls(code), one(GET, "http://user-service/users"));
}

#[test]
fn non_feign_interface_is_not_a_call() {
    let code = r#"
package p;
public interface UserApi {
    @GetMapping("/users")
    List<User> all();
}
"#;
    assert_eq!(rest_calls(code), vec![]);
}

#[test]
fn feign_interface_request_mapping_prefix() {
    let code = r#"
package p;
@FeignClient("store")
@RequestMapping("/api")
public interface StoreClient {
    @GetMapping("/orders/{id}")
    Order get(@PathVariable("id") String id);
}
"#;
    assert_eq!(rest_calls(code), one(GET, "http://store/api/orders/{id}"));
}

#[test]
fn feign_root_mapping_keeps_slash() {
    let code = r#"
package p;
@FeignClient(name = "service-b")
public interface ServiceBClient {
    @RequestMapping(value = "/", method = RequestMethod.GET)
    String printServiceB();
}
"#;
    assert_eq!(rest_calls(code), one(GET, "http://service-b/"));
}

/// `(method, target)` of each call after Pass 2, in source order.
fn python_calls(code: &str) -> Vec<(HttpMethod, String)> {
    let record = python_extractor::extraction::parse::extract_syntactic(code, "p/a.py").unwrap();
    let project = build_project_ir(vec![record]);
    let calls = &project.files[0].raw_restcalls;
    let mut calls: Vec<_> = calls.iter().collect();
    calls.sort_by_key(|c| c.source_span.start_byte);
    calls
        .iter()
        .map(|c| (c.http_method, c.target_uri.clone()))
        .collect()
}

#[test]
fn urllib_calls_in_every_import_form() {
    for (import, module) in [
        ("from urllib.request import Request, urlopen", ""),
        ("import urllib.request", "urllib.request."),
        ("from urllib import request", "request."),
    ] {
        let code = format!(
            "{import}\n\ndef f(url, data):\n    {module}urlopen('http://a/1')\n    {module}urlopen(url, data)\n    r = {module}Request('http://a/2', method='PUT')\n    {module}urlopen(r)\n    {module}urlopen({module}Request('http://a/3', None))\n"
        );
        let want = [
            (HttpMethod::GET, "http://a/1"),
            (HttpMethod::POST, "url"),
            (HttpMethod::PUT, "http://a/2"),
            (HttpMethod::GET, "http://a/3"),
        ];
        let want = want.map(|(method, target)| (method, target.to_string()));
        assert_eq!(python_calls(&code), want, "{import}");
    }
}

#[test]
fn request_variable_of_another_function_does_not_hide_a_call() {
    let code = "from urllib.request import Request, urlopen\n\ndef a():\n    t = Request('http://a/1')\n    urlopen(t)\n\ndef b():\n    t = 'http://a/2'\n    urlopen(t)\n";
    let want = [(GET, "http://a/1".to_string()), (GET, "t".to_string())];
    assert_eq!(python_calls(code), want);
}

#[test]
fn request_of_another_library_is_no_urllib_call() {
    let code = "from starlette.requests import Request\n\ndef f(url):\n    Request(url)\n";
    assert_eq!(python_calls(code), []);
}
