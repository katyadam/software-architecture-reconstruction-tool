//! MicroProfile REST clients: `@RegisterRestClient` interfaces (#411).

use std::collections::HashMap;

use env_scraper::ScopedEnv;
use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::pass_module::PerFileModuleConsts,
    placeholders::{bind_clients, scopes_in_memory},
};

const POM: &str = "<project><artifactId>a</artifactId></project>";
const PACKAGE: &str = "package org.acme;\nimport jakarta.ws.rs.*;\n";
const ITEM: &str = r#"@GET @Path("/{id}") Uni<String> byId(String id);"#;

/// The targets of the calls, then the paths of the endpoints. `settings`: the properties;
/// `constants`: the environment; `more`: other types, each in its own file.
fn found(client: &str, settings: &str, constants: &[(&str, &str)], more: &[&str]) -> Vec<String> {
    let mut files = vec![
        ("a/pom.xml".to_string(), POM.to_string()),
        (
            "a/src/main/resources/application.properties".to_string(),
            settings.to_string(),
        ),
    ];
    for (i, code) in [client].iter().chain(more).enumerate() {
        let path = format!("a/src/main/java/org/acme/F{i}.java");
        files.push((path, format!("{PACKAGE}{code}")));
    }
    let scopes = scopes_in_memory(&files);
    let mut records: Vec<_> = files
        .iter()
        .filter_map(|(path, text)| dispatch_syntactic(text, path).unwrap())
        .collect();
    let constants = constants
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()));
    let constants: HashMap<String, String> = constants.collect();
    bind_clients(&mut records, &scopes, (&ScopedEnv::default(), &constants));
    let (none, consts) = (HashMap::new(), PerFileModuleConsts::default());
    let ir = evaluate(&build_project_ir(records), &none, &HashMap::new(), &consts);
    let calls = ir.restcalls.iter();
    let calls = calls.map(|c| format!("{:?} {}", c.http_method, c.target_uri));
    let endpoints = ir.endpoints.iter().map(|e| format!("serves {}", e.uri));
    calls.chain(endpoints).collect()
}

fn client(arguments: &str, body: &str) -> String {
    format!(
        "@Path(\"/items\") @RegisterRestClient({arguments}) public interface Client {{ {body} }}"
    )
}

#[test]
fn url_from_the_settings() {
    let (key, none) = (r#"configKey = "my-stock""#, "");
    let base = r#"configKey = "my-stock", baseUri = "http://base""#;
    for (arguments, settings, host) in [
        (
            key,
            "quarkus.rest-client.my-stock.url=http://b:80",
            "http://b:80",
        ),
        (
            key,
            "quarkus.rest-client.my-stock.uri=http://b/",
            "http://b",
        ),
        (
            key,
            "quarkus.rest-client.my-stock.url=http\\://b",
            "http://b",
        ),
        (key, "quarkus.rest-client.my-stock.url=b:80", "http://b:80"),
        (key, "my-stock/mp-rest/url=http://b", "http://b"),
        (
            none,
            "quarkus.rest-client.\"org.acme.Client\".url=http://b",
            "http://b",
        ),
        (none, "quarkus.rest-client.Client.url=http://b", "http://b"),
        (none, "org.acme.Client/mp-rest/uri=http://b", "http://b"),
        (
            key,
            "my-stock/mp-rest/url=http://b\nmy-stock/mp-rest/uri=http://c",
            "http://c",
        ),
        (
            key,
            "my-stock/mp-rest/url=http://b\n%prod.my-stock/mp-rest/url=http://c\n%dev.my-stock/mp-rest/url=http://d",
            "http://c",
        ),
        (key, "my-stock/mp-rest/url=${X:http://b}", "http://b"),
        (key, "my-stock/mp-rest/url=${X}", "{X}"),
        (key, "my-stock/mp-rest/url=http://${X}:80", "http://{X}:80"),
        (key, "my-stock/mp-rest/url=http://me:S3CRET@b", "http://b"),
        (base, "my-stock/mp-rest/url=http://b", "http://b"),
        (base, "", "http://base"),
        (r#"baseUri = "http://me:S3CRET@b""#, "", "http://b"),
    ] {
        let got = found(&client(arguments, ITEM), settings, &[], &[]);
        assert_eq!(got, [format!("GET {host}/items/{{id}}")], "{settings}");
    }
    for settings in ["", "my-stock/mp-rest/url=", "other/mp-rest/url=http://b"] {
        let got = found(&client(key, ITEM), settings, &[], &[]);
        assert!(got.is_empty(), "{settings}: {got:?}");
    }
}

#[test]
fn environment_wins_over_the_settings() {
    let client = client(r#"configKey = "my-stock""#, ITEM);
    let setting = "quarkus.rest-client.my-stock.url=${STOCK:http://c}";
    let profile = "%prod.quarkus.rest-client.my-stock.url=http://c";
    for (settings, name) in [
        (setting, "QUARKUS_REST_CLIENT_MY_STOCK_URL"),
        (profile, "QUARKUS_REST_CLIENT_MY_STOCK_URL"),
        ("", "QUARKUS_REST_CLIENT_MY_STOCK_URL"),
        (setting, "STOCK"),
    ] {
        let got = found(&client, settings, &[(name, "http://b")], &[]);
        assert_eq!(got, ["GET http://b/items/{id}"], "{name}");
    }
}

#[test]
fn methods_of_the_interface() {
    let settings = "Client/mp-rest/url=http://b";
    for (body, expected) in [
        ("@POST String add(String b);", vec!["POST http://b/items"]),
        (r#"default String x() { return ""; }"#, vec![]),
        (r#"@Path("/{id}") Sub sub(String id);"#, vec![]),
    ] {
        assert_eq!(found(&client("", body), settings, &[], &[]), expected);
    }
    // The contract is an interface of its own, as for Feign.
    let api = format!(r#"@Path("/items") interface Api {{ {ITEM} }}"#);
    let heir = "@RegisterRestClient interface Client extends Api { }";
    let got = found(heir, settings, &[], &[&api]);
    assert_eq!(got, ["GET http://b/items/{id}", "serves /items/{id}"]);
    let own = heir.replace("interface", "@Path(\"/own\") interface");
    let got = found(&own, settings, &[], &[&api]);
    assert_eq!(got, ["GET http://b/own/{id}", "serves /items/{id}"]);
}

#[test]
fn only_an_implemented_client_is_an_endpoint() {
    let client = client("", ITEM);
    let by_interface = "interface Mid extends Client { }";
    for (more, is_served) in [
        (vec![], false),
        (vec![by_interface], false),
        (vec!["class R implements Client { }"], true),
        (vec![by_interface, "class R implements Mid { }"], true),
        (vec!["class R implements Other { }"], false),
    ] {
        let got = found(&client, "", &[], &more);
        assert_eq!(!got.is_empty(), is_served, "{more:?}: {got:?}");
    }
}

#[test]
fn work_does_not_explode() {
    let settings = |count: usize| -> String {
        let urls = (0..count).map(|i| format!("k{i}/mp-rest/url=http://h{i}\n"));
        urls.collect()
    };
    let interface = |i: usize, above: &str| {
        format!(
            "@Path(\"/c{i}\") @RegisterRestClient(configKey = \"k{i}\") interface C{i} extends Lib{above} {{ @GET String c{i}(); }}"
        )
    };
    let targets = |clients: &[String]| {
        let more: Vec<&str> = clients.iter().map(String::as_str).collect();
        found("class Main { }", &settings(clients.len()), &[], &more).len()
    };
    let start = std::time::Instant::now();
    let alone: Vec<String> = (0..300).map(|i| interface(i, "")).collect();
    assert_eq!(targets(&alone), 300);
    // Three ways up from each: a client has its own request and those of all above it.
    let many_ways = (0..24).map(|i| {
        let above = (0..i).rev().take(3).map(|j| format!(", C{j}"));
        interface(i, &above.collect::<String>())
    });
    assert_eq!(targets(&many_ways.collect::<Vec<_>>()), 24 * 25 / 2);
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}
