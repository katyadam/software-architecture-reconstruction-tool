//! The target of a route whose host names no service: a loopback address or a placeholder
//! without a value. Its port and the paths of the routes to it can tell the service.

use std::collections::BTreeSet;

use agentic_models::{ConnectionPoint, ServiceId};
use models::RouteTarget;
use models::configuration::ServiceDescription;
use models::interaction_kind::{host_of, is_reflexive, port_of};
use models::placeholders::OPEN;

use crate::http;

/// What the routes of one gateway to one address say about the target.
pub struct Evidence<'a> {
    pub gateway: &'a ServiceId,
    pub address: &'a str,
    /// Path patterns that reach the target unchanged.
    pub paths: Vec<&'a str>,
}

/// The only service that fits the port and every path; those that fit no service say nothing.
/// The port alone is enough for a loopback address only: an unknown host can be any host.
pub fn target(
    found: &Evidence,
    services: &[ServiceDescription],
    endpoints: &[&ConnectionPoint],
) -> Option<ServiceId> {
    let is_loopback = is_loopback(found.address);
    if !is_loopback && !is_host_unknown(found.address) {
        return None;
    }
    let owners = port_owners(found.address, services);
    let gateway = found.gateway.0.as_str();
    if is_loopback && owners.contains(gateway) {
        return None;
    }
    let mut fits: Vec<BTreeSet<&str>> = found
        .paths
        .iter()
        .map(|path| serving(path, gateway, endpoints))
        .filter(|names| !names.is_empty())
        .collect();
    if fits.is_empty() && !is_loopback {
        return None;
    }
    if !owners.is_empty() {
        fits.push(owners);
    }
    let left = fits.into_iter().reduce(|a, b| &a & &b)?;
    match left.into_iter().collect::<Vec<_>>()[..] {
        [name] => Some(ServiceId(name.to_string())),
        _ => None,
    }
}

pub fn is_loopback(address: &str) -> bool {
    is_reflexive(address, &[], &[])
}

/// `localhost:80` and `127.0.0.1:80/` are the same address; two unknown ports are not.
pub fn is_same_address(a: &RouteTarget, b: &RouteTarget) -> bool {
    let same_port = match (a, b) {
        (RouteTarget::Url(a), RouteTarget::Url(b)) if is_loopback(a) && is_loopback(b) => {
            port_of(a).is_some() && port_of(a) == port_of(b)
        }
        _ => false,
    };
    same_port || a == b
}

/// `http://${HOST}:80` or `${customer.url}`; not `https://api.${REGION}.example.com`.
fn is_host_unknown(address: &str) -> bool {
    let host = match address.contains("://") {
        true => host_of(address),
        false => address.split('/').next().unwrap_or_default(),
    };
    host.starts_with(OPEN) && host.find('}') == Some(host.len() - 1)
}

/// Services with a configured url on the port of `address`.
fn port_owners<'s>(address: &str, services: &'s [ServiceDescription]) -> BTreeSet<&'s str> {
    let Some(port) = port_of(address) else {
        return BTreeSet::new();
    };
    services
        .iter()
        .filter(|sd| sd.urls.iter().any(|url| port_of(url) == Some(port)))
        .map(|sd| sd.name.as_str())
        .collect()
}

/// Services other than the gateway with an endpoint that the path pattern covers.
fn serving<'e>(path: &str, gateway: &str, endpoints: &[&'e ConnectionPoint]) -> BTreeSet<&'e str> {
    endpoints
        .iter()
        .filter(|e| http::covers(path, e, false))
        .map(|e| e.service.0.as_str())
        .filter(|name| *name != gateway)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::points::endpoint;
    use models::Endpoint;

    const SERVICES: &[(&str, &[&str])] = &[
        ("gw", &["http://gw:8080"]),
        ("order", &["http://order:8081"]),
        ("stock", &["http://stock:8082"]),
        ("audit", &["http://audit:8082"]),
        ("plain", &[]),
    ];
    const ENDPOINTS: &[(&str, &str)] = &[
        ("order", "/orders"),
        ("order", "/orders/{id}"),
        ("order", "/api/v1/orders/{id}/lines"),
        ("audit", "/orders"),
        ("stock", "/stock/{id}"),
        ("plain", "/plain"),
        ("gw", "/plain"),
    ];

    fn found(address: &str, paths: &[&str]) -> Option<String> {
        let services: Vec<_> = SERVICES
            .iter()
            .map(|(name, urls)| ServiceDescription {
                name: name.to_string(),
                urls: urls.iter().map(|u| u.to_string()).collect(),
                ..Default::default()
            })
            .collect();
        let points: Vec<_> = ENDPOINTS
            .iter()
            .map(|(service, uri)| {
                let e = Endpoint {
                    uri: uri.to_string(),
                    ..Default::default()
                };
                endpoint(e, ServiceId(service.to_string()))
            })
            .collect();
        let evidence = Evidence {
            gateway: &ServiceId("gw".into()),
            address,
            paths: paths.to_vec(),
        };
        let points: Vec<_> = points.iter().collect();
        target(&evidence, &services, &points).map(|id| id.0)
    }

    #[test]
    fn port_and_paths_must_agree() {
        for (address, paths, want) in [
            ("http://localhost:8081", &[][..], Some("order")),
            ("http://127.0.0.1:8081/x", &["/unknown"], Some("order")),
            ("http://localhost:8081", &["/stock/**"], None),
            // Two services have the port, two the path, one has both.
            ("http://localhost:8082", &[], None),
            ("http://localhost:8082", &["/orders"], Some("audit")),
            ("http://localhost:9000", &["/orders"], None),
            ("http://localhost:9000", &[], None),
        ] {
            assert_eq!(
                found(address, paths).as_deref(),
                want,
                "{address} {paths:?}"
            );
        }
    }

    #[test]
    fn all_paths_to_one_address_count() {
        let at = "http://localhost:9000";
        assert_eq!(
            found(at, &["/orders", "/orders/{x}"]).as_deref(),
            Some("order")
        );
        assert_eq!(found(at, &["/orders/{x}", "/stock/**"]), None);
        assert_eq!(found(at, &["/**"]), None);
        assert_eq!(found(at, &["/{version}/**"]), None);
        let nested = found(at, &["/api/{version}/orders/**"]);
        assert_eq!(nested.as_deref(), Some("order"));
        let rest = found(at, &["/api/{*rest}"]);
        assert_eq!(rest.as_deref(), Some("order"));
    }

    #[test]
    fn same_address_in_other_words() {
        let same = |a: &str, b: &str| {
            is_same_address(&RouteTarget::Url(a.into()), &RouteTarget::Url(b.into()))
        };
        assert!(same("http://localhost:80", "http://127.0.0.1:80/"));
        assert!(same("${a.url}", "${a.url}"));
        assert!(!same("http://localhost:${A}", "http://localhost:${B}"));
        assert!(!same("${a.url}", "${b.url}"));
    }

    #[test]
    fn own_port_is_the_gateway() {
        assert_eq!(found("http://localhost:8080", &["/stock/**"]), None);
        assert_eq!(
            found("http://localhost", &["/plain"]).as_deref(),
            Some("plain")
        );
    }

    #[test]
    fn unknown_host_needs_a_path() {
        for (address, paths, want) in [
            ("${stock.url}", &["/stock/**"][..], Some("stock")),
            ("http://${HOST}:8080", &["/stock/**"], None),
            ("http://${HOST}:8081", &[], None),
            ("http://${HOST}:8081", &["/orders"], Some("order")),
            ("http://example.com:8081", &["/orders/{id}"], None),
            ("http://example.com:${PORT}", &["/orders/{id}"], None),
            ("https://api.${REGION}.example.com", &["/orders/{id}"], None),
            ("${NAME}.example.com/x", &["/orders/{id}"], None),
        ] {
            assert_eq!(
                found(address, paths).as_deref(),
                want,
                "{address} {paths:?}"
            );
        }
    }
}
