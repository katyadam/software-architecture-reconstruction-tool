use agentic_models::{Dependency, InteractionKind, Protocol};
use models::configuration::{Attribution, ServiceDescription};
use models::{ConfigRoute, ConfigurationData, Endpoint, RestCall, RouteTarget, TargetHint};

use crate::match_static;
use crate::points::tests::ir;

fn svc(name: &str) -> ServiceDescription {
    ServiceDescription {
        name: name.into(),
        base_dir_path: format!("p/{name}"),
        urls: vec![format!("http://{}:8000", name.replace('_', "-"))],
        java_analysis: None,
    }
}

fn route(service: &str, target: RouteTarget) -> ConfigRoute {
    ConfigRoute {
        file_path: format!("p/{service}/src/main/resources/application.yml"),
        owner_root: None,
        path: Some("/x/**".into()),
        target_path: None,
        hint: Default::default(),
        framework: "zuul".into(),
        target,
    }
}

fn call(from: &str, to: &str) -> RestCall {
    RestCall {
        target_uri: format!("http://{to}:8000/x"),
        file_path: format!("p/{from}/C.java"),
        ..Default::default()
    }
}

fn ep(service: &str) -> Endpoint {
    Endpoint {
        uri: "/x".into(),
        file_path: format!("p/{service}/E.java"),
        ..Default::default()
    }
}

fn deps(
    names: &[&str],
    calls: Vec<RestCall>,
    routes: Vec<ConfigRoute>,
) -> Vec<(String, String, InteractionKind)> {
    let config = ConfigurationData {
        service_descriptions: names.iter().map(|n| svc(n)).collect(),
    };
    let mut ir = ir(names.iter().map(|n| ep(n)).collect(), calls, vec![]);
    ir.config_routes = routes;
    let (m, _) = match_static(&ir, &config, &Attribution::default(), &[]).expect("matches");
    m.sdg
        .dependencies
        .iter()
        .filter(|d: &&Dependency| d.protocol == Protocol::Http)
        .map(|d| (d.source.0.clone(), d.target.0.clone(), d.kind))
        .collect()
}

#[test]
fn implicit_routes_reach_entry_services_only() {
    let got = deps(
        &["edge", "auth", "composite", "product"],
        vec![call("composite", "product")],
        vec![route("edge", RouteTarget::Discovered)],
    );
    let g = InteractionKind::Gateway;
    assert_eq!(
        got,
        vec![
            (
                "composite".into(),
                "product".into(),
                InteractionKind::Business
            ),
            ("edge".into(), "auth".into(), g),
            ("edge".into(), "composite".into(), g),
        ]
    );
}

#[test]
fn explicit_service_id_folds_and_business_wins() {
    let got = deps(
        &["gateway", "customers_service", "order"],
        vec![call("gateway", "order")],
        vec![
            route(
                "gateway",
                RouteTarget::ServiceId("customers-service".into()),
            ),
            route("gateway", RouteTarget::Url("http://order:8000".into())),
            route("gateway", RouteTarget::Url("http://example.com".into())),
        ],
    );
    assert_eq!(
        got,
        vec![
            (
                "gateway".into(),
                "customers_service".into(),
                InteractionKind::Gateway
            ),
            ("gateway".into(), "order".into(), InteractionKind::Business),
        ]
    );
}

#[test]
fn shared_file_route_belongs_to_owner() {
    let mut r = route("config", RouteTarget::ServiceId("account".into()));
    r.owner_root = Some("p/gateway".into());
    let got = deps(&["config", "gateway", "account"], vec![], vec![r]);
    assert_eq!(
        got,
        vec![("gateway".into(), "account".into(), InteractionKind::Gateway)]
    );
}

#[test]
fn unresolved_gateway_is_no_entry_service() {
    let got = deps(
        &["zuul", "proxy", "order"],
        vec![],
        vec![
            route("zuul", RouteTarget::Discovered),
            route("proxy", RouteTarget::Url("http://example.com".into())),
        ],
    );
    assert_eq!(
        got,
        vec![("zuul".into(), "order".into(), InteractionKind::Gateway)]
    );
}

#[test]
fn route_outside_services_gives_no_link() {
    let routes = vec![
        route("edge", RouteTarget::ServiceId("order".into())),
        route("edge", RouteTarget::Discovered),
    ];
    let config = ConfigurationData {
        service_descriptions: vec![svc("order")],
    };
    let mut ir = ir(vec![ep("order")], vec![], vec![]);
    ir.config_routes = routes;
    let (m, metrics) = match_static(&ir, &config, &Attribution::default(), &[]).expect("matches");
    assert!(m.sdg.dependencies.is_empty(), "{:?}", m.sdg.dependencies);
    assert_eq!((metrics.routes.found, metrics.routes.unassigned), (2, 2));
}

#[test]
fn routes_to_one_loopback_address_share_their_paths() {
    let routes = ["/a/x", "/b/x"].map(|path| ConfigRoute {
        path: Some(path.into()),
        hint: TargetHint::PortAndPath,
        ..route("edge", RouteTarget::Url("http://localhost:9000".into()))
    });
    let at = |service: &str, uri: &str| Endpoint {
        uri: uri.into(),
        ..ep(service)
    };
    let endpoints = vec![
        at("both", "/a/x"),
        at("both", "/b/x"),
        at("one", "/a/x"),
        at("other", "/b/x"),
    ];
    let config = ConfigurationData {
        service_descriptions: ["edge", "both", "one", "other"].map(svc).into(),
    };
    let run = |routes: &[ConfigRoute]| {
        let mut ir = ir(endpoints.clone(), vec![], vec![]);
        ir.config_routes = routes.to_vec();
        let (m, _) = match_static(&ir, &config, &Attribution::default(), &[]).expect("matches");
        let targets = m.sdg.dependencies.iter().map(|d| d.target.0.clone());
        targets.collect::<Vec<_>>()
    };
    assert_eq!(run(&routes), ["both"]);
    assert!(run(&routes[..1]).is_empty());
    let [a, b] = &routes;
    let respelled = ConfigRoute {
        target: RouteTarget::Url("http://127.0.0.1:9000/".into()),
        ..b.clone()
    };
    assert_eq!(run(&[a.clone(), respelled]), ["both"]);
    let of_other_file = ConfigRoute {
        file_path: "p/edge/src/main/resources/application-dev.yml".into(),
        ..b.clone()
    };
    assert!(run(&[a.clone(), of_other_file]).is_empty());
    let hintless = routes.map(|r| ConfigRoute {
        hint: TargetHint::None,
        ..r
    });
    assert!(run(&hintless).is_empty());
}

/// `<file> <uri>` of each receiver, `-` for a link without one.
fn reached(paths: &[Option<&str>], endpoints: Vec<Endpoint>) -> Vec<String> {
    let config = ConfigurationData {
        service_descriptions: ["gw", "order", "stock"].map(svc).to_vec(),
    };
    let mut ir = ir(endpoints, vec![], vec![]);
    let of_path = |path: &Option<&str>| ConfigRoute {
        path: path.map(str::to_string),
        target_path: path.map(str::to_string),
        ..route("gw", RouteTarget::ServiceId("order".into()))
    };
    ir.config_routes = paths.iter().map(of_path).collect();
    let (m, metrics) = match_static(&ir, &config, &Attribution::default(), &[]).expect("matches");
    assert_eq!(metrics.routes.linked, paths.len());
    let [d] = &m.sdg.dependencies[..] else {
        panic!("one dependency: {:?}", m.sdg.dependencies);
    };
    let receiver = |l: &agentic_models::Link| match &l.receiver {
        Some(r) => crate::http::path(r).to_string(),
        None => "-".into(),
    };
    d.links.iter().map(receiver).collect()
}

fn at(service: &str, uri: &str) -> Endpoint {
    Endpoint {
        uri: uri.into(),
        ..ep(service)
    }
}

#[test]
fn route_names_the_endpoints_it_reaches() {
    let all = || {
        let of_order = [
            "/orders",
            "/orders-archive",
            "/orders/new",
            "/orders/{id}",
            "/{id}/x",
        ];
        let mut all = of_order.map(|uri| at("order", uri)).to_vec();
        all.push(at("stock", "/orders"));
        all
    };
    for (paths, want) in [
        (
            &[Some("/orders/**")][..],
            &["/orders", "/orders/new", "/orders/{id}"][..],
        ),
        (&[Some("/orders")], &["/orders"]),
        (&[Some("/orders/7")], &["/orders/{id}"]),
        (&[Some("/orders/new")], &["/orders/new"]),
        (
            &[Some("/**")],
            &[
                "/orders",
                "/orders-archive",
                "/orders/new",
                "/orders/{id}",
                "/{id}/x",
            ],
        ),
        (&[Some("/stock/**")], &["-"]),
        (&[None], &["-"]),
        (
            &[Some("/orders-archive"), Some("/orders/*"), None],
            &["-", "/orders-archive", "/orders/new", "/orders/{id}"],
        ),
    ] {
        assert_eq!(reached(paths, all()), want, "{paths:?}");
    }
}

#[test]
fn many_routes_and_endpoints() {
    let paths: Vec<String> = (0..500).map(|i| format!("/r{i}/**")).collect();
    let paths: Vec<_> = paths.iter().map(|p| Some(p.as_str())).collect();
    let endpoint = |i| at("order", &format!("/r{}/e{i}", i % 500));
    assert_eq!(
        reached(&paths, (0..5000).map(endpoint).collect()).len(),
        5000
    );
}
