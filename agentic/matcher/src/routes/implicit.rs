//! Implicit discovery routes: the gateway reaches every entry service, one no
//! other non-gateway service calls in the business view.

use std::collections::BTreeSet;

use agentic_models::{CodeElement, ConnectionPoint, InteractionKind, Link, Service, ServiceId};

use super::link;

const WHY: &str = "implicit discovery route: no business caller among non-gateway services";

/// One link per (discovered route, entry service). `links` are all other
/// links; `gateways` every service that declares a route.
pub fn links(
    discovered: &[ConnectionPoint],
    links: &[(ServiceId, Link)],
    services: &[Service],
    gateways: &BTreeSet<ServiceId>,
) -> Vec<(ServiceId, Link)> {
    let called: BTreeSet<&ServiceId> = links
        .iter()
        .filter(|(t, l)| {
            l.kind == InteractionKind::Business
                && l.initiator.service != *t
                && !gateways.contains(&l.initiator.service)
        })
        .map(|(t, _)| t)
        .collect();
    let entries: Vec<ServiceId> = services
        .iter()
        .map(|s| ServiceId(s.name.clone()))
        .filter(|s| !s.0.is_empty() && !gateways.contains(s) && !called.contains(s))
        .collect();
    let mut out = Vec::new();
    for point in discovered {
        let CodeElement::Route(route) = &point.element else {
            continue;
        };
        for e in &entries {
            out.push((e.clone(), link(route, point.clone(), Some(WHY.into()))));
        }
    }
    out
}
