use agentic_models::{Dependency, InteractionKind, Protocol};
use models::configuration::{Attribution, ServiceDescription};
use models::{ConfigRoute, ConfigurationData, Endpoint, RestCall, RouteTarget};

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
