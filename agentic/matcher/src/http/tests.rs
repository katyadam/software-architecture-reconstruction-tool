use super::*;
use crate::points::{endpoint, rest_call};
use agentic_models::{CodeElement, ServiceId};
use models::{Endpoint, HttpMethod, RestCall, configuration::ServiceDescription};

fn svc(name: &str, port: u16) -> ServiceDescription {
    ServiceDescription {
        java_analysis: None,
        name: name.into(),
        base_dir_path: String::new(),
        urls: vec![format!("http://{name}:{port}")],
    }
}

/// An endpoint point with the config entry of its service.
type Ep = (ConnectionPoint, ServiceDescription);

fn ep(service: &ServiceDescription, method: HttpMethod, uri: &str) -> Ep {
    let e = Endpoint {
        http_method: method,
        uri: uri.into(),
        ..Default::default()
    };
    (
        endpoint(e, ServiceId(service.name.clone())),
        service.clone(),
    )
}

fn call(method: HttpMethod, target: &str) -> ConnectionPoint {
    let data = RestCall {
        http_method: method,
        target_uri: target.into(),
        ..Default::default()
    };
    rest_call(data, ServiceId("ts-basic-service".into()), target)
}

fn target(call: &ConnectionPoint) -> &str {
    match &call.element {
        CodeElement::RestCall(c) => &c.target_uri,
        _ => "",
    }
}

fn refs(eps: &[Ep]) -> Vec<&ConnectionPoint> {
    eps.iter().map(|(p, _)| p).collect()
}

/// The endpoints' services plus the caller's.
fn config(eps: &[Ep]) -> Vec<ServiceDescription> {
    eps.iter()
        .map(|(_, sd)| sd.clone())
        .chain([svc("ts-basic-service", 15680)])
        .collect()
}

fn found<'a>(call: &ConnectionPoint, eps: &'a [Ep]) -> Vec<(&'a ConnectionPoint, MatchTag)> {
    let cfg = config(eps);
    candidates(call, target(call), &refs(eps), &Services::new(&cfg))
}

fn run(call: &ConnectionPoint, eps: &[Ep]) -> Vec<(String, MatchTag)> {
    found(call, eps)
        .into_iter()
        .map(|(e, t)| (path(e).to_string(), t))
        .collect()
}

fn station() -> ServiceDescription {
    svc("ts-station-service", 12345)
}

fn order() -> ServiceDescription {
    svc("ts-order-service", 12031)
}

const ORDER: &str = "http://ts-order-service:12031/api/v1/orderservice/order";

#[test]
fn literal_path_beats_shorter_collection() {
    let s = station();
    let eps = [
        ep(&s, HttpMethod::GET, "/api/v1/stationservice/stations"),
        ep(
            &s,
            HttpMethod::GET,
            "/api/v1/stationservice/stations/id/{stationNameForId}",
        ),
    ];
    let c = call(
        HttpMethod::GET,
        "http://ts-station-service:12345/api/v1/stationservice/stations/id/{end_place}",
    );
    assert_eq!(
        run(&c, &eps),
        vec![(
            "/api/v1/stationservice/stations/id/{stationNameForId}".into(),
            MatchTag::Template
        )]
    );
}

#[test]
fn order_status_hole_picks_status_endpoint() {
    let o = order();
    let eps = [
        ep(
            &o,
            HttpMethod::GET,
            "/api/v1/orderservice/order/price/{orderId}",
        ),
        ep(
            &o,
            HttpMethod::GET,
            "/api/v1/orderservice/order/status/{orderId}/{status}",
        ),
    ];
    let c = call(
        HttpMethod::GET,
        &format!("{ORDER}/status/{{orderId}}/{{status}}"),
    );
    assert_eq!(
        run(&c, &eps),
        vec![(
            "/api/v1/orderservice/order/status/{orderId}/{status}".into(),
            MatchTag::Template
        )]
    );
}

#[test]
fn literal_dominates_template() {
    let o = order();
    let eps = [
        ep(&o, HttpMethod::GET, "/api/v1/orderservice/order/tickets"),
        ep(&o, HttpMethod::GET, "/api/v1/orderservice/order/{id}"),
    ];
    let c = call(HttpMethod::GET, &format!("{ORDER}/tickets"));
    assert_eq!(
        run(&c, &eps),
        vec![("/api/v1/orderservice/order/tickets".into(), MatchTag::Exact)]
    );
}

/// `(service, uri)` of the endpoints that a GET of `target` reaches.
fn served(target: &str, endpoints: &[(&str, &str)]) -> Vec<String> {
    let eps: Vec<_> = endpoints
        .iter()
        .map(|(name, uri)| ep(&svc(name, 8080), HttpMethod::GET, uri))
        .collect();
    found(&call(HttpMethod::GET, target), &eps)
        .into_iter()
        .map(|(e, _)| format!("{}{}", e.service.0, path(e)))
        .collect()
}

#[test]
fn unknown_value_prefers_a_variable() {
    let eps = [
        ("beta", "/order/{orderId}"),
        ("beta", "/order/admin"),
        ("beta", "/order/query"),
    ];
    for target in ["http://beta:8080/order/{id}", "{url}/order/{id}"] {
        assert_eq!(served(target, &eps), ["beta/order/{orderId}"], "{target}");
    }
    assert_eq!(
        served("http://beta:8080/order/{id}", &eps[1..]),
        ["beta/order/admin", "beta/order/query"]
    );
}

/// Each service keeps an endpoint: a variable of one says nothing about the others.
#[test]
fn variable_removes_no_other_service() {
    let eps = [
        ("beta", "/order/{id}"),
        ("beta", "/order/admin"),
        ("gamma", "/order/admin"),
        ("old", "/order/admin"),
        ("old", "/order/{id}"),
    ];
    assert_eq!(
        served("http://alias:8080/order/{x}", &eps),
        ["beta/order/{id}", "gamma/order/admin", "old/order/{id}"]
    );
}

/// `{url}` stands for the base url, not for one value.
#[test]
fn base_url_is_no_unknown_value() {
    let eps = [("beta", "/api/orders"), ("beta", "/{tenant}/orders")];
    assert_eq!(served("{url}/orders", &eps).len(), 2);
    assert_eq!(
        served("http://beta:8080/{x}/orders", &eps),
        ["beta/{tenant}/orders"]
    );
}

#[test]
fn host_restricts_to_service() {
    let consign = svc("ts-consign-service", 16111);
    let config = svc("ts-config-service", 15679);
    let eps = [
        ep(
            &consign,
            HttpMethod::POST,
            "/api/v1/consignservice/consigns",
        ),
        ep(&config, HttpMethod::POST, "/api/v1/configservice/configs"),
    ];
    let c = call(
        HttpMethod::POST,
        "http://ts-consign-service:16111/api/v1/consignservice/consigns",
    );
    let got = found(&c, &eps);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0.service.0, "ts-consign-service");
    assert_eq!(got[0].1, MatchTag::Exact);
}

#[test]
fn lost_prefix_matches_as_suffix_when_host_known() {
    let eps = [ep(
        &svc("clinical-data-service", 8000),
        HttpMethod::GET,
        "/cases/{case_id}",
    )];
    let c = call(
        HttpMethod::GET,
        "http://clinical-data-service:8000/v3/cases/{id}",
    );
    assert_eq!(
        run(&c, &eps),
        vec![("/cases/{case_id}".into(), MatchTag::Suffix)]
    );
}

#[test]
fn lost_prefix_ignored_when_host_unknown() {
    let eps = [ep(
        &svc("clinical-data-service", 8000),
        HttpMethod::GET,
        "/cases/{case_id}",
    )];
    let c = call(HttpMethod::GET, "/v3/cases/{id}");
    assert!(run(&c, &eps).is_empty());
}

#[test]
fn leading_hole_suffix_matches_any_service() {
    let eps = [ep(
        &svc("ts-preserve-service", 14568),
        HttpMethod::GET,
        "/api/v1/preserveservice/preserve",
    )];
    let c = call(HttpMethod::GET, "{url}/api/v1/preserveservice/preserve");
    assert_eq!(
        run(&c, &eps),
        vec![("/api/v1/preserveservice/preserve".into(), MatchTag::Suffix)]
    );
}

#[test]
fn unconfigured_host_falls_back_to_full_path_match() {
    let eps = [ep(
        &station(),
        HttpMethod::GET,
        "/api/v1/stationservice/stations",
    )];
    let c = call(
        HttpMethod::GET,
        "http://station-alias/api/v1/stationservice/stations",
    );
    assert_eq!(
        run(&c, &eps),
        vec![("/api/v1/stationservice/stations".into(), MatchTag::Exact)]
    );
}

#[test]
fn method_mismatch_excluded() {
    let eps = [ep(
        &station(),
        HttpMethod::GET,
        "/api/v1/stationservice/stations",
    )];
    let c = call(
        HttpMethod::POST,
        "http://ts-station-service:12345/api/v1/stationservice/stations",
    );
    assert!(run(&c, &eps).is_empty());
}

#[test]
fn output_independent_of_endpoint_order() {
    let (o, s) = (order(), station());
    let mut eps = vec![
        ep(&o, HttpMethod::GET, "/api/v1/orderservice/order/{id}"),
        ep(&o, HttpMethod::GET, "/api/v1/orderservice/order/tickets"),
        ep(&s, HttpMethod::GET, "/api/v1/orderservice/order/{id}"),
        ep(&s, HttpMethod::GET, "/api/v1/stationservice/stations"),
    ];
    // Unconfigured host -> every other service in scope, ties across services.
    let c = call(
        HttpMethod::GET,
        "http://alias/api/v1/orderservice/order/{x}",
    );
    let named = |eps: &[Ep]| -> Vec<(String, String, MatchTag)> {
        found(&c, eps)
            .into_iter()
            .map(|(e, t)| (e.service.0.clone(), path(e).to_string(), t))
            .collect()
    };
    let forward = named(&eps);
    eps.reverse();
    assert_eq!(forward, named(&eps));
    assert_eq!(forward.len(), 2);
}
#[test]
fn pure_hole_call_has_no_candidates() {
    let (consign, config) = (
        svc("ts-consign-service", 16111),
        svc("ts-config-service", 15679),
    );
    let eps = [
        ep(
            &consign,
            HttpMethod::POST,
            "/api/v1/consignservice/consigns",
        ),
        ep(
            &consign,
            HttpMethod::POST,
            "/api/v1/consignservice/consigns/{id}",
        ),
        ep(&config, HttpMethod::POST, "/api/v1/configservice/configs"),
    ];
    assert!(run(&call(HttpMethod::POST, "{requestUrl}"), &eps).is_empty());
}

#[test]
fn two_hole_call_has_no_candidates() {
    let eps = [ep(&station(), HttpMethod::GET, "/x/{id}")];
    assert!(run(&call(HttpMethod::GET, "{a}/{b}"), &eps).is_empty());
}

#[test]
fn no_fuzzy_guess() {
    let mds = svc("medical-data-service", 5000);
    let eps = [ep(&mds, HttpMethod::GET, "/v3/cases")];
    assert!(run(&call(HttpMethod::GET, "/v3/case"), &eps).is_empty());
    let glued = call(HttpMethod::GET, "http://medical-data-service:5000url");
    assert!(run(&glued, &[ep(&mds, HttpMethod::GET, "/jobs")]).is_empty());
}

#[test]
fn static_link_fact() {
    let mds = svc("medical-data-service", 8000);
    let eps = [ep(&mds, HttpMethod::GET, "/v3/cases/{case_id}")];
    let target = "http://medical-data-service:8000/v3/cases/{id}";
    let c = call(HttpMethod::GET, target);
    let [(r, tag)] = found(&c, &eps)[..] else {
        panic!("one candidate");
    };
    let fact = static_fact(tag, r, target);
    assert_eq!((fact.id.0.as_str(), fact.tool.as_str()), ("f1", "static"));
    assert_eq!(fact.args, "template");
    assert_eq!(
        fact.text,
        format!("medical-data-service | GET /v3/cases/{{case_id}} <- {target}")
    );
}

#[test]
fn root_call_matches_root_endpoint_of_known_host() {
    let b = svc("service-b", 8080);
    let eps = [
        ep(&b, HttpMethod::GET, "/"),
        ep(&b, HttpMethod::GET, "/{id}"),
    ];
    let c = call(HttpMethod::GET, "http://service-b:8080/");
    let got: Vec<_> = found(&c, &eps).iter().map(|(r, t)| (path(r), *t)).collect();
    assert_eq!(got, vec![("/", MatchTag::Exact)]);
}

#[test]
fn root_call_needs_known_host() {
    let b = svc("service-b", 8080);
    let eps = [ep(&b, HttpMethod::GET, "/")];
    assert!(found(&call(HttpMethod::GET, "/"), &eps).is_empty());
    let only_var = [ep(&b, HttpMethod::GET, "/{id}")];
    assert!(found(&call(HttpMethod::GET, "http://service-b:8080/"), &only_var).is_empty());
}

#[test]
fn unassigned_receiver_skipped() {
    let none = svc("", 0);
    let eps = [ep(&none, HttpMethod::POST, "/uaa/users")];
    assert!(
        found(
            &call(HttpMethod::POST, "http://auth-service/uaa/users"),
            &eps
        )
        .is_empty()
    );
}

/// Services that a GET of `/items` on `host` reaches; `beta` and `decoy` serve it, `idle` serves nothing.
fn reached(host: &str) -> Vec<String> {
    let eps = [
        ep(&svc("beta", 8080), HttpMethod::GET, "/items"),
        ep(&svc("decoy", 8080), HttpMethod::GET, "/items"),
        ep(&svc("idle", 8080), HttpMethod::POST, "/items"),
    ];
    let c = call(HttpMethod::GET, &format!("http://{host}/items"));
    found(&c, &eps)
        .into_iter()
        .map(|(e, _)| e.service.0.clone())
        .collect()
}

#[test]
fn cluster_name_is_its_service() {
    for host in [
        "beta.shop",
        "beta.shop:8080",
        "beta.shop.svc",
        "beta.shop.svc.cluster.local:8080",
    ] {
        assert_eq!(reached(host), ["beta"], "{host}");
    }
}

#[test]
fn known_host_without_the_endpoint_reaches_nobody() {
    assert!(reached("idle:8080").is_empty());
}

#[test]
fn public_host_reaches_nobody() {
    for host in ["api.example.com", "beta.example.com:443", "api.example.io"] {
        assert!(reached(host).is_empty(), "{host}");
    }
}

#[test]
fn other_unknown_host_falls_back_to_the_path() {
    for host in [
        "alias:8080",
        "test-beta",
        "10.0.0.5:8080",
        "alias.shop",
        "{host}",
        "{env}.example.com",
    ] {
        assert_eq!(reached(host), ["beta", "decoy"], "{host}");
    }
}

#[test]
fn host_of_any_entry_with_the_name() {
    let (first, last) = (svc("beta", 8080), svc("beta", 8080));
    let last = ServiceDescription {
        urls: vec!["http://beta-admin".into()],
        ..last
    };
    let eps = [
        ep(&first, HttpMethod::GET, "/items"),
        ep(&last, HttpMethod::GET, "/admin"),
    ];
    let c = call(HttpMethod::GET, "http://beta:8080/items");
    assert_eq!(run(&c, &eps), vec![("/items".into(), MatchTag::Exact)]);
}

/// True when a GET of `target` reaches `beta`, which serves `uri`.
fn reached_by_path(target: &str, uri: &str) -> bool {
    let eps = [ep(&svc("beta", 8080), HttpMethod::GET, uri)];
    !run(&call(HttpMethod::GET, target), &eps).is_empty()
}

#[test]
fn version_is_no_evidence_for_an_unknown_host() {
    for (target, uri) in [
        (
            "http://vault:8200/v1/{e}/data/{a}/{b}",
            "/v1/jobs/{i}/tree/items",
        ),
        ("{url}/v1/{a}", "/v1/{x}"),
        ("/v1/{a}", "/v1/{x}"),
        ("{url}/{a}/v2/{b}", "/jobs/v2/{x}"),
        ("{url}/v1/v2/{a}", "/v1/v2/{x}"),
        ("{url}/V1.0/{a}", "/V1.0/{x}"),
        ("http://alias:8080/v1", "/v1"),
        ("{url}/v1/{a}", "/v1/user-{x}"),
        ("{url}/v1/user-{a}", "/v1/order-{x}"),
        ("{url}/v1/user-{a}.json", "/v1/order-{x}.json"),
        ("{url}/v1/{a}.json", "/v1/{x}.xml"),
        ("{url}/v1/:id", "/v1/{x}"),
        ("{url}/v1/{a}", "/v1/{x:[0-9]{3}}"),
    ] {
        assert!(!reached_by_path(target, uri), "{target} {uri}");
    }
}

#[test]
fn version_does_not_weaken_other_evidence() {
    for (target, uri) in [
        ("{url}/v1/items/{a}", "/v1/items/{x}"),
        ("http://beta:8080/v1/{a}", "/v1/{x}"),
        ("http://beta:8080/v1", "/v1"),
        ("{url}/v/{a}", "/v/{x}"),
        ("{url}/v1beta/{a}", "/v1beta/{x}"),
        ("{url}/video/{a}", "/video/{x}"),
        ("{url}/v1/users{query}", "/v1/users"),
        ("http://alias:8080/v1/users-{a}", "/v1/users-{x}"),
        ("{url}/v1/{a}.json", "/v1/{x}.json"),
        ("{url}/v1/{a}:cancel", "/v1/{x}:cancel"),
        ("{url}/v1/{a}-report-{b}", "/v1/{x}-report-{y}"),
    ] {
        assert!(reached_by_path(target, uri), "{target} {uri}");
    }
}

#[test]
fn word_beside_a_hole_is_evidence() {
    for (target, uri) in [
        ("{url}/users{query}", "/users"),
        ("http://beta:8080/users{query}", "/users"),
        ("http://alias:8080/users{query}", "/users"),
        ("{url}/user-{a}", "/user-{x}"),
        ("/users{query}", "/users"),
    ] {
        assert!(reached_by_path(target, uri), "{target} {uri}");
    }
}

#[test]
fn weak_text_beside_a_hole_is_no_evidence() {
    for (target, uri) in [
        ("{url}/user-{a}", "/order-{x}"),
        ("{url}/user{query}", "/users"),
        ("{url}/{a}.json", "/{x}.json"),
        ("{url}/v{n}/{a}", "/v{n}/{x}"),
        ("{url}/v1{query}", "/v1"),
        ("{url}/v1.{n}/{a}", "/v1.{n}/{x}"),
        ("{url}/:id", "/:id"),
        ("{url}/${a.path}/{b}", "/${c.path}/{x}"),
        // The first segment can be the base url.
        ("/users{query}", "/admin/users"),
    ] {
        assert!(!reached_by_path(target, uri), "{target} {uri}");
    }
}

#[test]
fn equal_segment_beats_a_word_beside_a_hole() {
    let eps = [
        ep(&svc("beta", 8080), HttpMethod::GET, "/orders/users"),
        ep(&svc("gamma", 8080), HttpMethod::GET, "/api/{kind}/users"),
    ];
    let c = call(HttpMethod::GET, "{url}/orders/users{query}");
    assert_eq!(
        run(&c, &eps),
        vec![("/orders/users".into(), MatchTag::Suffix)]
    );
}

#[test]
fn unknown_method_reaches_every_endpoint_with_the_path() {
    let eps = [
        ep(&svc("beta", 8080), HttpMethod::GET, "/items"),
        ep(&svc("beta", 8080), HttpMethod::POST, "/items"),
        ep(&svc("beta", 8080), HttpMethod::GET, "/orders"),
    ];
    let c = call(HttpMethod::Unknown, "http://beta:8080/items");
    let items = ("/items".to_string(), MatchTag::Exact);
    assert_eq!(run(&c, &eps), vec![items.clone(), items]);
}

#[test]
fn application_path_can_be_left_out() {
    let order = svc("ts-order-service", 12031);
    let e = Endpoint {
        uri: "/ctx/rest/orders/{id}".into(),
        bare_uri: Some("/ctx/orders/{id}".into()),
        ..Default::default()
    };
    let eps = [(endpoint(e, ServiceId(order.name.clone())), order)];
    let is_found = |target: &str| !found(&call(HttpMethod::GET, target), &eps).is_empty();
    assert!(is_found("http://proxy/ctx/rest/orders/7"));
    assert!(is_found("http://proxy/ctx/orders/7"));
    assert!(!is_found("http://proxy/ctx/api/orders/7"));
    assert!(!is_found("http://proxy/orders/7"));
    assert!(covers("/ctx/orders/**", &eps[0].0));
    assert!(!covers("/orders/**", &eps[0].0));
}

#[test]
fn applications_that_serve_one_handler_are_one_candidate() {
    let order = svc("ts-order-service", 12031);
    let of = |version: &str| {
        let e = Endpoint {
            uri: format!("/{version}/orders"),
            bare_uri: Some("/orders".into()),
            ..Default::default()
        };
        (endpoint(e, ServiceId(order.name.clone())), order.clone())
    };
    let eps = [of("v1"), of("v2")];
    let count = |target: &str| found(&call(HttpMethod::GET, target), &eps).len();
    assert_eq!(count("http://proxy/orders"), 1);
    assert_eq!(count("http://proxy/v2/orders"), 1);
    assert_eq!(count("{base}/orders"), 1);
}

#[test]
fn hole_for_the_application_path_is_no_better_match() {
    let (order, stock) = (
        svc("ts-order-service", 12031),
        svc("ts-stock-service", 12032),
    );
    let e = Endpoint {
        uri: "/rest/orders/items/{id}".into(),
        bare_uri: Some("/orders/items/{id}".into()),
        ..Default::default()
    };
    let eps = [
        (endpoint(e, ServiceId(order.name.clone())), order),
        ep(&stock, HttpMethod::GET, "/orders/items/{id}"),
    ];
    for target in ["{base}/orders/items/{id}", "{url}/items/{id}"] {
        assert_eq!(
            found(&call(HttpMethod::GET, target), &eps).len(),
            2,
            "{target}"
        );
    }
}
