//! Connection points from every extracted element, with their service ids.

mod guests;
pub(crate) mod message;
mod shared;

use agentic_models::{Address, CodeElement, ConnectionPoint, PointId, Protocol, ServiceId, Side};
use models::configuration::{Attribution, ServiceDescription};
use models::interaction_kind::host_of;
use models::ir::evaluted::EvaluatedIR;
use models::substitute::Substituter;
use models::{Endpoint, HttpMethod, MessageEdge, MessageRole, RestCall};

use crate::metrics::Metrics;
use crate::topology::Topology;

fn point(
    side: Side,
    element: CodeElement,
    service: ServiceId,
    address: Address,
) -> ConnectionPoint {
    ConnectionPoint {
        id: element.point_id(),
        service,
        side,
        protocol: element.protocol(),
        address,
        element,
    }
}

/// `target` is the call target after constant substitution.
pub fn rest_call(call: RestCall, service: ServiceId, target: &str) -> ConnectionPoint {
    let host = Some(host_of(target).to_string()).filter(|h| !h.is_empty());
    let address = Address::Http {
        method: Some(call.http_method).filter(|m| *m != HttpMethod::Unknown),
        host,
        path: path_of(target).to_string(),
    };
    point(
        Side::Initiator,
        CodeElement::RestCall(call),
        service,
        address,
    )
}

pub fn endpoint(endpoint: Endpoint, service: ServiceId) -> ConnectionPoint {
    let address = Address::Http {
        method: Some(endpoint.http_method),
        host: None,
        path: endpoint.uri.clone(),
    };
    point(
        Side::Receiver,
        CodeElement::Endpoint(endpoint),
        service,
        address,
    )
}

/// Producers initiate, consumers receive; `None` for topology roles
/// (bindings, declarations), which are no points.
fn side_of(role: &MessageRole) -> Option<Side> {
    match role {
        MessageRole::Producer => Some(Side::Initiator),
        MessageRole::Consumer => Some(Side::Receiver),
        _ => None,
    }
}

/// The destination gets constant substitution, as REST targets do.
pub fn message(
    edge: MessageEdge,
    side: Side,
    service: ServiceId,
    substituter: &Substituter,
) -> ConnectionPoint {
    let address = message::address(&edge, substituter);
    point(side, CodeElement::Message(edge), service, address)
}

#[derive(Debug, Default)]
pub struct Points {
    pub initiators: Vec<ConnectionPoint>,
    pub receivers: Vec<ConnectionPoint>,
    pub topology: Topology,
}

/// Every element of `ir` as a point, one per owning service. Unassigned
/// initiators are dropped, unassigned receivers stay under the empty service;
/// both are counted.
pub fn build(
    ir: &EvaluatedIR,
    owners: &Owners,
    substituter: &Substituter,
    metrics: &mut Metrics,
) -> Points {
    let mut out = Points::default();
    add_restcalls(ir, owners, substituter, metrics, &mut out);
    for e in &ir.endpoints {
        let ids = assigned(
            &e.file_path,
            Protocol::Http,
            Side::Receiver,
            owners,
            metrics,
        );
        out.receivers
            .extend(per_owner(or_empty(ids), |id| endpoint(e.clone(), id)));
    }
    let foreign = shared::foreign(&ir.message_sites, owners);
    let guests = guests::guests(&ir.message_sites, owners);
    for (at, m) in ir.message_edges.iter().enumerate() {
        let is_own = |service: &str| !foreign.contains(&(at, service));
        let address = || message::address(m, substituter);
        let is_known = || !matches!(address(), Address::Unresolved { .. });
        let ids_of = |ids| guests::join(&guests, (at, ids), is_known);
        add_message(
            (m, &is_own, &ids_of),
            owners,
            substituter,
            metrics,
            &mut out,
        );
    }
    out
}

fn add_restcalls(
    ir: &EvaluatedIR,
    owners: &Owners,
    substituter: &Substituter,
    metrics: &mut Metrics,
    out: &mut Points,
) {
    let foreign = shared::foreign(&ir.restcall_sites, owners);
    let guests = guests::guests(&ir.restcall_sites, owners);
    for (at, c) in ir.restcalls.iter().enumerate() {
        let ids = assigned(
            &c.file_path,
            Protocol::Http,
            Side::Initiator,
            owners,
            metrics,
        );
        let target = substituter.apply(&c.target_uri);
        let ids = guests::join(&guests, (at, ids), || guests::has_known_host(&target));
        let calls = per_owner(ids, |id| rest_call(c.clone(), id, &target));
        out.initiators.extend(
            calls
                .into_iter()
                .filter(|p| !foreign.contains(&(at, p.service.0.as_str()))),
        );
    }
}

/// `is_own`: does the edge count for the service with this name? `ids_of`: the services of the
/// file, and those that run the code of another one there.
fn add_message(
    (m, is_own, ids_of): (
        &MessageEdge,
        &dyn Fn(&str) -> bool,
        &dyn Fn(Vec<ServiceId>) -> Vec<ServiceId>,
    ),
    owners: &Owners,
    substituter: &Substituter,
    metrics: &mut Metrics,
    out: &mut Points,
) {
    let protocol = Protocol::from(&m.protocol);
    let Some(side) = side_of(&m.role) else {
        metrics.of(protocol).topology += 1;
        let owners = owners
            .attribution
            .services_of(&m.file_path, owners.services);
        let ids = owners.iter().map(|sd| ServiceId(sd.name.clone())).collect();
        let mut ids = or_empty(ids_of(ids));
        ids.retain(|id| is_own(&id.0));
        out.topology.add(message::substituted(m, substituter), ids);
        return;
    };
    let ids = ids_of(assigned(&m.file_path, protocol, side, owners, metrics));
    let make = |id| message(m.clone(), side, id, substituter);
    let (ids, points) = match side {
        Side::Initiator => (ids, &mut out.initiators),
        Side::Receiver => (or_empty(ids), &mut out.receivers),
    };
    let own = per_owner(ids, make).into_iter();
    points.extend(own.filter(|p| is_own(&p.service.0)));
}

/// The configured services and who owns which file.
pub struct Owners<'a> {
    pub services: &'a [ServiceDescription],
    pub attribution: &'a Attribution,
}

/// The file's services; when there is none, logs it and counts it per protocol.
fn assigned(
    file: &str,
    protocol: Protocol,
    side: Side,
    owners: &Owners,
    metrics: &mut Metrics,
) -> Vec<ServiceId> {
    let found = owners.attribution.services_of(file, owners.services);
    if found.is_empty() {
        eprintln!("[matcher] unassigned: {file}");
        let m = metrics.of(protocol);
        match side {
            Side::Initiator => m.unassigned_initiators += 1,
            Side::Receiver => m.unassigned_receivers += 1,
        }
    }
    found.iter().map(|sd| ServiceId(sd.name.clone())).collect()
}

/// The empty service for an unassigned receiver.
fn or_empty(ids: Vec<ServiceId>) -> Vec<ServiceId> {
    match ids.is_empty() {
        true => vec![ServiceId::default()],
        false => ids,
    }
}

/// One point per service; copies of a shared element get `@service` ids.
fn per_owner(
    ids: Vec<ServiceId>,
    make: impl Fn(ServiceId) -> ConnectionPoint,
) -> Vec<ConnectionPoint> {
    let shared = ids.len() > 1;
    ids.into_iter()
        .map(|id| {
            let mut p = make(id);
            if shared {
                p.id = PointId(format!("{}@{}", p.id.0, p.service.0));
            }
            p
        })
        .collect()
}

/// `target` without scheme and authority; a relative target is kept whole.
fn path_of(target: &str) -> &str {
    match target.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("", |i| &rest[i..]),
        None => target,
    }
}

#[cfg(test)]
pub(crate) mod tests;
