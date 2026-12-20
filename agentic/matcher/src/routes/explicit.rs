//! A route's service-id or URL target -> the configured service it names.

use agentic_models::ServiceId;
use models::RouteTarget;
use models::configuration::ServiceDescription;
use models::interaction_kind::host_of;

/// The service whose name or url host equals the target, `-` and `_` alike.
pub fn target(target: &RouteTarget, services: &[ServiceDescription]) -> Option<ServiceId> {
    let key = match target {
        RouteTarget::ServiceId(id) => fold(id),
        RouteTarget::Url(url) => fold(host_of(url)),
        RouteTarget::Discovered => return None,
    };
    if key.is_empty() {
        return None;
    }
    services
        .iter()
        .find(|sd| fold(&sd.name) == key || sd.urls.iter().any(|u| fold(host_of(u)) == key))
        .map(|sd| ServiceId(sd.name.clone()))
}

fn fold(s: &str) -> String {
    s.trim().to_ascii_lowercase().replace('_', "-")
}
