//! Config routes -> gateway links. Explicit targets link in the static pass;
//! `Discovered` routes wait for `Plan::finish`, which knows the business links.

mod evidence;
mod explicit;
mod implicit;

use agentic_models::{
    Address, CodeElement, ConnectionPoint, Fact, FactId, InteractionKind, Link, MatchSource,
    ServiceId, Side,
};
use models::interaction_kind::host_of;
use models::placeholders::OPEN;
use models::{ConfigRoute, RouteTarget, TargetHint};

use std::collections::BTreeSet;

use crate::http;
use crate::metrics::Metrics;
use crate::points::Owners;

use evidence::Evidence;
pub use evidence::is_loopback;
pub use implicit::links as implicit_links;

const TOOL: &str = "config_route";
const WHY: &str = "the only service that fits the port and paths of the routes to this address";

#[derive(Debug, Default)]
pub struct Routed {
    pub links: Vec<(ServiceId, Link)>,
    /// Initiators of `Discovered` routes, expanded by `implicit_links`.
    pub discovered: Vec<ConnectionPoint>,
    /// Every service that declares a route, resolved or not.
    pub gateways: BTreeSet<ServiceId>,
}

/// Explicit routes linked to their target service; discovered ones kept.
pub fn plan(
    routes: &[ConfigRoute],
    owners: &Owners,
    receivers: &[ConnectionPoint],
    metrics: &mut Metrics,
) -> Routed {
    let endpoints: Vec<&ConnectionPoint> = receivers
        .iter()
        .filter(|r| matches!(r.element, CodeElement::Endpoint(_)) && !r.service.0.is_empty())
        .collect();
    let owned = owned(routes, owners, metrics);
    let mut out = Routed::default();
    for (id, route) in &owned {
        out.gateways.insert(id.clone());
        let point = initiator(route, id.clone());
        if route.target == RouteTarget::Discovered {
            out.discovered.push(point);
            continue;
        }
        let named = explicit::target(&route.target, owners.services).map(|t| (t, None));
        let found = named.or_else(|| {
            let found = evidence(id, route, &owned)?;
            let target = evidence::target(&found, owners.services, &endpoints)?;
            Some((target, Some(WHY.into())))
        });
        match found {
            Some((t, why)) if t != *id => {
                metrics.routes.linked += 1;
                let links = links(route, &t, link(route, point, why), &endpoints);
                out.links.extend(links.into_iter().map(|l| (t.clone(), l)));
            }
            _ => metrics.routes.unresolved += 1,
        }
    }
    out
}

/// `link` once per endpoint of `target` that the route reaches, or as it is if none is known.
fn links(
    route: &ConfigRoute,
    target: &ServiceId,
    link: Link,
    endpoints: &[&ConnectionPoint],
) -> Vec<Link> {
    let Some(path) = &route.target_path else {
        return vec![link];
    };
    let reached = endpoints
        .iter()
        .filter(|e| e.service == *target && http::covers(path, e, true));
    let reached: Vec<_> = reached.collect();
    // `/orders/new` goes to an endpoint of that name, not to `/orders/{id}`.
    let exact = reached.iter().filter(|e| http::path(e) == path);
    let exact: Vec<_> = exact.map(|e| http::method(e)).collect();
    let is_literal = http::is_literal(path);
    let is_shadowed = |e: &ConnectionPoint| {
        is_literal && http::path(e) != path && exact.contains(&http::method(e))
    };
    let named: Vec<Link> = reached
        .iter()
        .filter(|e| !is_shadowed(e))
        .map(|e| Link {
            receiver: Some((**e).clone()),
            ..link.clone()
        })
        .collect();
    if named.is_empty() { vec![link] } else { named }
}

/// Every route with each service that owns its file; routes without one are counted.
fn owned<'a>(
    routes: &'a [ConfigRoute],
    owners: &Owners,
    metrics: &mut Metrics,
) -> Vec<(ServiceId, &'a ConfigRoute)> {
    let mut out = Vec::new();
    for route in routes {
        metrics.routes.found += 1;
        let file = match &route.owner_root {
            Some(root) => format!("{root}/"),
            None => route.file_path.clone(),
        };
        let ids = owners.attribution.services_of(&file, owners.services);
        if ids.is_empty() {
            eprintln!("[matcher] unassigned route: {file}");
            metrics.routes.unassigned += 1;
        }
        out.extend(ids.iter().map(|sd| (ServiceId(sd.name.clone()), route)));
    }
    out
}

/// The address of `route` with the paths of all routes to it in the same file: another file
/// can be another profile, with another service there.
fn evidence<'a>(
    gateway: &'a ServiceId,
    route: &'a ConfigRoute,
    owned: &'a [(ServiceId, &ConfigRoute)],
) -> Option<Evidence<'a>> {
    let (RouteTarget::ServiceId(address) | RouteTarget::Url(address)) = &route.target else {
        return None;
    };
    if route.hint == TargetHint::None {
        return None;
    }
    let paths = owned
        .iter()
        .filter(|(id, r)| id == gateway && r.file_path == route.file_path)
        .filter(|(_, r)| r.hint == TargetHint::PortAndPath)
        .filter(|(_, r)| evidence::is_same_address(&r.target, &route.target))
        .filter_map(|(_, r)| r.path.as_deref())
        .filter(|path| !path.contains(OPEN));
    Some(Evidence {
        gateway,
        address,
        paths: paths.collect(),
    })
}

fn initiator(route: &ConfigRoute, service: ServiceId) -> ConnectionPoint {
    let host = match &route.target {
        RouteTarget::ServiceId(id) => Some(id.clone()),
        RouteTarget::Url(url) => Some(host_of(url).to_string()).filter(|h| !h.is_empty()),
        RouteTarget::Discovered => None,
    };
    let element = CodeElement::Route(route.clone());
    ConnectionPoint {
        id: element.point_id(),
        service,
        side: Side::Initiator,
        protocol: element.protocol(),
        address: Address::Http {
            method: None,
            host,
            path: route.path.clone().unwrap_or_default(),
        },
        element,
    }
}

/// A gateway link with no receiving point; `why` is added to the route fact.
fn link(r: &ConfigRoute, point: ConnectionPoint, why: Option<String>) -> Link {
    let text = format!(
        "{} route {} -> {} in {}",
        r.framework,
        r.path.as_deref().unwrap_or("*"),
        r.target,
        r.file_path
    );
    Link {
        evidence: vec![Fact {
            id: FactId("f1".into()),
            tool: TOOL.into(),
            args: r.file_path.clone(),
            text: why.map_or(text.clone(), |w| format!("{text}; {w}")),
        }],
        initiator: point,
        receiver: None,
        kind: InteractionKind::Gateway,
        match_source: MatchSource::Static,
        confidence: None,
    }
}

#[cfg(test)]
mod tests;
