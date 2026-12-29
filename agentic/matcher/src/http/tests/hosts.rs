//! Which services the host of a call limits it to.

use super::*;
use agentic_models::InteractionKind;
use std::collections::BTreeMap;

fn with_urls(name: &str, urls: &[&str]) -> ServiceDescription {
    ServiceDescription {
        name: name.into(),
        urls: urls.iter().map(|url| url.to_string()).collect(),
        ..Default::default()
    }
}

/// Services that a GET of `/items` on `host` reaches from `alpha`. `stock` is a name of `beta`,
/// `me` one of `alpha`.
fn reached(services: &[ServiceDescription], host: &str) -> Vec<String> {
    let names = [("stock", "beta"), ("my-stock", "beta"), ("me", "alpha")];
    let names: BTreeMap<_, _> = names.map(|(n, s)| (n.into(), s.into())).into();
    let known = Services::new(services).with_hosts(&names);
    let eps: Vec<_> = services
        .iter()
        .map(|sd| ep(sd, HttpMethod::GET, "/items"))
        .collect();
    let url = format!("http://{host}/items");
    let mut call = call(HttpMethod::GET, &url);
    call.service = ServiceId("alpha".into());
    let found = candidates(&call, &url, &refs(&eps), &known);
    let reached = found.iter().map(|(e, _)| {
        let is_own = e.service == call.service;
        let kind = request_kind(&call, &url, Some(e), &known);
        assert_eq!(kind == InteractionKind::Reflexive, is_own, "{host}");
        e.service.0.clone()
    });
    reached.collect()
}

#[test]
fn port_of_a_shared_host() {
    let services = [
        with_urls("alpha", &["http://localhost:1", "http://dev:1"]),
        with_urls(
            "beta",
            &["http://localhost:2", "http://dev:2", "http://dev:4"],
        ),
        with_urls(
            "decoy",
            &["http://localhost:3", "http://dev:3", "http://dev:4"],
        ),
    ];
    for host in ["localhost:2", "dev:2", "DEV:2"] {
        assert_eq!(reached(&services, host), ["beta"], "{host}");
    }
    // No service, or more than one, has the port.
    for host in ["dev:9", "dev:4"] {
        assert_eq!(reached(&services, host), ["beta", "decoy"], "{host}");
    }
}

#[test]
fn port_is_not_needed_for_the_host_of_one() {
    let services = [svc("alpha", 1), svc("beta", 2), svc("decoy", 3)];
    assert_eq!(reached(&services, "beta:3"), ["beta"]);
}

#[test]
fn cluster_name_with_an_unknown_part() {
    let services = [svc("alpha", 1), svc("beta", 2), svc("decoy", 3)];
    for host in [
        "beta.{ns}.svc.cluster.local:80",
        "beta.{cfg.ns}.svc.{domain}",
        "beta.shop-{ns}.svc",
        "stock.{ns}.svc",
    ] {
        assert_eq!(reached(&services, host), ["beta"], "{host}");
    }
    for host in [
        "x.{ns}.svc",
        "{beta}.{ns}.svc",
        "beta-{a}.b.svc",
        "beta.{ns}",
    ] {
        assert_eq!(reached(&services, host), ["beta", "decoy"], "{host}");
    }
}

#[test]
fn names_beside_the_urls() {
    let services = ["alpha", "beta", "decoy"].map(|name| with_urls(name, &[]));
    for host in ["stock", "STOCK:80", "my_stock", "my-stock.shop.svc"] {
        assert_eq!(reached(&services, host), ["beta"], "{host}");
    }
    assert_eq!(reached(&services, "me:80"), ["alpha"]);
    assert_eq!(reached(&services, "other"), ["beta", "decoy"]);
    assert!(reached(&services, "stock.example.com").is_empty());
}

#[test]
fn full_host_of_a_url_goes_before_a_name() {
    let services = [
        with_urls("alpha", &[]),
        with_urls("stock-b", &["http://stock.b.svc.cluster.local"]),
        with_urls("beta", &["http://stock.a.svc.cluster.local"]),
    ];
    let host = "stock.b.svc.cluster.local";
    assert_eq!(reached(&services, host), ["stock-b"]);
}

/// Go code: `"http://" + stock + "/items"` gives the target `http://stock/items`.
#[test]
fn bare_go_variable_is_no_name() {
    let services = ["beta", "decoy"].map(|name| with_urls(name, &[]));
    let names = BTreeMap::from(
        [("stock", "beta"), ("my-stock", "beta")].map(|(n, s)| (n.into(), s.into())),
    );
    let known = Services::new(&services).with_hosts(&names);
    let limit = |target: &str| {
        let data = RestCall {
            file_path: "a.go".into(),
            ..Default::default()
        };
        let call = rest_call(data, ServiceId("alpha".into()), target);
        super::super::hosts::limit(&call, target, &known).map(|names| names.len())
    };
    assert_eq!(limit("http://stock/items"), None);
    assert_eq!(limit("http://stock.my-ns.svc/items"), None);
    assert_eq!(limit("http://my_stock/items"), None);
    assert_eq!(limit("http://my-stock/items"), Some(1));
}

#[test]
fn local_port_tells_a_service() {
    let services = [
        with_urls("alpha", &["http://alpha:90"]),
        with_urls("beta", &["http://beta:80"]),
        with_urls("decoy", &["http://decoy:80"]),
    ];
    let ports = [("8080", "alpha"), ("8081", "beta"), ("8082", "decoy")];
    let ports = ports.map(|(p, s)| (p.to_string(), s.to_string())).into();
    let known = Services::new(&services).with_local_ports(&ports);
    let eps: Vec<_> = services
        .iter()
        .map(|sd| ep(sd, HttpMethod::GET, "/items"))
        .collect();
    for (url, want) in [
        ("http://localhost:8081/items", &["beta"][..]),
        ("http://127.0.0.1:8081/items", &["beta"]),
        ("http://LOCALHOST:8082/items", &["decoy"]),
        ("http://localhost:8081/other", &[]),
        ("http://localhost:8080/items", &["alpha"]),
        // As without ports: the caller itself.
        ("http://localhost:9999/items", &["alpha"]),
        ("http://localhost/items", &["alpha"]),
        ("http://localhost:{port}/items", &["alpha"]),
        ("http://localhost:80{port}/items", &["alpha"]),
        ("http://localhost:8081{path}/items", &[]),
        ("http://alpha:80{port}/items", &["alpha"]),
        // A port on another host says nothing about this one.
        ("http://{host}:8081/items", &["beta", "decoy"]),
    ] {
        let mut call = call(HttpMethod::GET, url);
        call.service = ServiceId("alpha".into());
        let found = candidates(&call, url, &refs(&eps), &known);
        let found: Vec<_> = found.iter().map(|(e, _)| e.service.0.as_str()).collect();
        assert_eq!(found, want, "{url}");
    }
}

#[test]
fn local_ports_leave_configured_urls_alone() {
    let ports = [("8080", "alpha"), ("8081", "beta"), ("8082", "decoy")];
    let ports = ports.map(|(p, s)| (p.to_string(), s.to_string())).into();
    for (local, url, want) in [
        ("beta", "http://localhost/items", "beta"),
        ("beta", "http://localhost:8082/items", "decoy"),
        ("alpha", "http://localhost/items", "alpha"),
        ("alpha", "http://localhost:8081/items", "beta"),
    ] {
        let services = ["alpha", "beta", "decoy"].map(|name| match name == local {
            true => with_urls(name, &["http://localhost"]),
            false => with_urls(name, &[]),
        });
        let known = Services::new(&services).with_local_ports(&ports);
        let eps = services
            .each_ref()
            .map(|sd| ep(sd, HttpMethod::GET, "/items"));
        let mut call = call(HttpMethod::GET, url);
        call.service = ServiceId("alpha".into());
        let found = candidates(&call, url, &refs(&eps), &known);
        let found: Vec<_> = found.iter().map(|(e, _)| e.service.0.as_str()).collect();
        assert_eq!(found, [want], "{local} {url}");
    }
}
