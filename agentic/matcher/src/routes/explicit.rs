//! A route's service-id or URL target -> the configured service it names.

use agentic_models::ServiceId;
use models::RouteTarget;
use models::configuration::ServiceDescription;
use models::interaction_kind::host_of;
use models::placeholders::OPEN;

use super::evidence::is_loopback;

/// The service whose name or url host equals the target, `-` and `_` alike. A loopback host
/// names no service, even if one is configured there.
pub fn target(target: &RouteTarget, services: &[ServiceDescription]) -> Option<ServiceId> {
    let key = match target {
        RouteTarget::ServiceId(id) => fold(id),
        RouteTarget::Url(url) if !is_loopback(url) => fold(host_of(url)),
        RouteTarget::Url(_) | RouteTarget::Discovered => return None,
    };
    if key.is_empty() {
        return None;
    }
    services
        .iter()
        .find(|sd| fold(&sd.name) == key || sd.urls.iter().any(|u| fold(host_of(u)) == key))
        .map(|sd| ServiceId(sd.name.clone()))
}

/// The name of a placeholder without a value can be the service name: `${ORDER_SERVICE}`.
fn fold(s: &str) -> String {
    let name = s.trim().replace(OPEN, "").replace('}', "");
    name.to_ascii_lowercase().replace('_', "-")
}
