//! Config routes -> gateway links. Explicit targets link in the static pass;
//! `Discovered` routes wait for `Plan::finish`, which knows the business links.

mod explicit;
mod implicit;

use agentic_models::{
    Address, CodeElement, ConnectionPoint, Fact, FactId, InteractionKind, Link, MatchSource,
    ServiceId, Side,
};
use models::interaction_kind::host_of;
use models::{ConfigRoute, RouteTarget};

use std::collections::BTreeSet;

use crate::metrics::Metrics;
use crate::points::Owners;

pub use implicit::links as implicit_links;

const TOOL: &str = "config_route";

#[derive(Debug, Default)]
pub struct Routed {
    pub links: Vec<(ServiceId, Link)>,
    /// Initiators of `Discovered` routes, expanded by `implicit_links`.
    pub discovered: Vec<ConnectionPoint>,
    /// Every service that declares a route, resolved or not.
    pub gateways: BTreeSet<ServiceId>,
}

/// Explicit routes linked to their target service; discovered ones kept.
pub fn plan(routes: &[ConfigRoute], owners: &Owners, metrics: &mut Metrics) -> Routed {
    let mut out = Routed::default();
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
        for id in ids.iter().map(|sd| ServiceId(sd.name.clone())) {
            out.gateways.insert(id.clone());
            let point = initiator(route, id);
            if route.target == RouteTarget::Discovered {
                out.discovered.push(point);
                continue;
            }
            match explicit::target(&route.target, owners.services) {
                Some(t) if t != point.service => out.links.push((t, link(route, point, None))),
                _ => metrics.routes.unresolved += 1,
            }
        }
    }
    metrics.routes.linked += out.links.len();
    out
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
