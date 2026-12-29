//! The services that the host of a call limits it to.

use std::collections::BTreeSet;

use agentic_models::{ConnectionPoint, ServiceId};
use models::interaction_kind::{host_of, is_reflexive, limiting_host, port_of};
use models::ir::language::Language;

use crate::routes::is_loopback;
use crate::services::Services;

/// Names of the services that `call` can reach by its host; `None` if only the path can tell.
pub(super) fn limit<'a>(
    call: &ConnectionPoint,
    target: &str,
    services: &'a Services,
) -> Option<BTreeSet<&'a str>> {
    let file = call.element.file();
    let cluster = cluster_url(target);
    let url = cluster.as_deref().unwrap_or(target);
    let host = limiting_host(url, file, services.all_urls());
    if let Some(host) = &host {
        let at_host = |u: &str| host_of(u).eq_ignore_ascii_case(host);
        let mut owners = services.with_url(at_host);
        // Services can share a host, such as `localhost`.
        if let Some(port) = port_of(target) {
            let at_port = services.with_port_url(|u| at_host(u) && port_of(u) == Some(port));
            if at_port.len() == 1 {
                owners = at_port;
            }
        }
        if !owners.is_empty() {
            owners.remove(call.service.0.as_str());
            return Some(owners);
        }
    }
    // Go code can hold a bare variable there, but none with a `-`.
    let is_marked = Language::from_path(file).marks_unknown_names();
    let name = limiting_host(&url.replace('_', "-"), file, &services.host_urls)
        .filter(|name| is_marked || name.contains('-') && url.contains(name));
    match name.and_then(|name| services.hosts.get(&name)) {
        Some(service) => Some([service.as_str()].into()),
        None => host.map(|_| BTreeSet::new()),
    }
}

/// `http://localhost:8081{name}` with the port of another service: no path of the caller.
pub(super) fn is_glued(target: &str, own: &ServiceId, services: &Services) -> bool {
    let base = target.split_once('{').map_or("", |(base, _)| base);
    let is_own = is_reflexive(base, services.urls(own, base), services.all_urls());
    port_of(target).is_none() && port_of(base).is_some() && is_loopback(base) && !is_own
}

/// `http://beta` for a cluster name with an unknown namespace or domain, `beta.{ns}.svc.{domain}`.
fn cluster_url(target: &str) -> Option<String> {
    let (service, rest) = host_of(target).split_once('.')?;
    let (namespace, domain) = rest.split_once(".svc")?;
    let is_label = !namespace.contains('.') || namespace.starts_with('{');
    let is_cluster = is_label && (domain.is_empty() || domain.starts_with('.'));
    let is_open = rest.contains('{') && !service.contains('{');
    (is_cluster && is_open).then(|| format!("http://{service}"))
}
