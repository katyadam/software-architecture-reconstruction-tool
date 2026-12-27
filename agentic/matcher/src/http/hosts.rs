//! The services that the host of a call limits it to.

use std::collections::BTreeSet;

use agentic_models::ConnectionPoint;
use models::interaction_kind::{host_of, limiting_host, port_of};

use crate::services::Services;

/// Names of the services that `call` can reach by its host; `None` if only the path can tell.
pub(super) fn limit<'a>(
    call: &ConnectionPoint,
    target: &str,
    services: &'a Services,
) -> Option<BTreeSet<&'a str>> {
    let (file, own) = (call.element.file(), call.service.0.as_str());
    let cluster = cluster_url(target);
    let url = cluster.as_deref().unwrap_or(target);
    let name = limiting_host(&url.replace('_', "-"), file, services.host_urls());
    if let Some(service) = name.and_then(|name| services.of_host(&name)) {
        return Some([service].into());
    }
    let host = limiting_host(url, file, services.all_urls())?;
    let mut owners = services.with_url(|u| host_of(u).eq_ignore_ascii_case(&host));
    // Services can share a host, such as `localhost`.
    if let Some(port) = port_of(target) {
        let at_port = services
            .with_url(|u| host_of(u).eq_ignore_ascii_case(&host) && port_of(u) == Some(port));
        if at_port.len() == 1 {
            owners = at_port;
        }
    }
    owners.remove(own);
    Some(owners)
}

/// The url of a cluster name with an unknown namespace or domain, `beta.{ns}.svc.{domain}`, with
/// `x` for the unknown parts.
fn cluster_url(target: &str) -> Option<String> {
    let mut host = String::new();
    let mut depth = 0;
    for c in host_of(target).chars() {
        match c {
            '{' => {
                depth += 1;
                host.push('x');
            }
            '}' => depth -= 1,
            _ if depth == 0 => host.push(c),
            _ => {}
        }
    }
    let service = host.split('.').next()?;
    let is_cluster = host.split('.').nth(2) == Some("svc") && host_of(target).starts_with(service);
    is_cluster.then(|| format!("http://{host}"))
}
