//! Classification of a single service interaction into an architectural view.
//!
//! The SDG feeds change-impact analysis and regression test selection, where a
//! missing edge is unsafe and a spurious edge is merely costly. So an edge that
//! does not belong in the *business* view is never deleted, it is tagged and
//! excluded from business scoring while remaining in the graph.

use super::InteractionKind;
use crate::ir::language::Language;

/// Hosts that always mean "the caller itself".
///
/// No bare `"::1"` here: `host_of` splits an unbracketed base uri at the
/// first colon, so a bare `::1` can never come out of it -- only the
/// bracketed `"[::1]"` form is reachable. Adding `"::1"` back would be dead.
pub const LOOPBACK_HOSTS: [&str; 4] = ["localhost", "127.0.0.1", "0.0.0.0", "[::1]"];

/// Final path segments that mean a liveness or health probe.
const HEALTH_SEGMENTS: &[&str] = &[
    "alive",
    "health",
    "healthz",
    "ready",
    "readiness",
    "live",
    "liveness",
    "ping",
];

/// The evidence `classify` decides on.
///
/// Deliberately `&str`s rather than `&RestCall` and `&Endpoint`: a new
/// protocol (gRPC, message queues) types its interactions by filling this in
/// from its own element types, with no edit to this module. gRPC puts its method
/// in `target_path` (`/grpc.health.v1.Health/Check` types as `HealthInfra` under
/// the existing rule); a queue puts the topic there and supplies a URI-shaped
/// target (`amqp://broker:5672`) in `target_uri`.
pub struct InteractionSignals<'a> {
    /// Path of the file the call site lives in.
    pub caller_file: &'a str,
    /// Resolved path, method, or topic. May be a full URL when no path is known.
    pub target_path: &'a str,
    /// The raw, unparsed target URI. May be relative, in which case it carries
    /// no host or port and is never reflexive.
    pub target_uri: &'a str,
}

/// Classify one interaction.
///
/// `own_urls` is the *calling* service's configured URL list verbatim (e.g.
/// `http://mds:8000`); `all_urls` is every service's configured URL list
/// flattened together. Both are passed through to `is_reflexive` verbatim --
/// this module stays the only place that knows how to parse them.
///
/// The early returns are in precedence order; see [`InteractionKind`].
pub fn classify(
    s: &InteractionSignals,
    own_urls: &[String],
    all_urls: &[String],
) -> InteractionKind {
    if Language::from_path(s.caller_file).is_test_path(s.caller_file) {
        return InteractionKind::TestOrigin;
    }
    if is_reflexive(s.target_uri, own_urls, all_urls) {
        return InteractionKind::Reflexive;
    }
    if is_health_path(s.target_path) {
        return InteractionKind::HealthInfra;
    }
    InteractionKind::Business
}

/// Does `target_uri` resolve to the caller itself?
///
/// Public because the builder needs this *before* matching, to decide whether a
/// restcall may match its own service's endpoints.
///
/// Ownership first, loopback as fallback -- a bare loopback host is not
/// enough, because a *different* service can be configured on `localhost` at
/// its own port (e.g. `loadtus-service` at `http://localhost:10005`), and
/// blanket-matching loopback would swallow that real cross-service edge:
///
/// 1. `target_uri`'s base uri (`host:port`) matches one of `own_urls` -> reflexive. Without
///    a known port, as in `http://shop:{port}/x`, the host is enough.
/// 2. Else it matches an base uri in `all_urls` (some other service owns it) -> not reflexive.
/// 3. Else the host is a bare loopback address -> reflexive.
/// 4. Else -> not reflexive.
pub fn is_reflexive(target_uri: &str, own_urls: &[String], all_urls: &[String]) -> bool {
    let base_uri = folded_base_uri(target_uri);
    if base_uri.is_empty() {
        return false;
    }
    let host = host_of(target_uri);
    let port = &base_uri[host.len()..];
    let is_port_unknown = port.is_empty() || port.contains('{');
    if own_urls.iter().any(|url| {
        folded_base_uri(url) == base_uri
            || is_port_unknown && host_of(url).eq_ignore_ascii_case(host)
    }) {
        return true;
    }
    if all_urls.iter().any(|url| folded_base_uri(url) == base_uri) {
        return false;
    }
    LOOPBACK_HOSTS.contains(&host_of(target_uri).to_ascii_lowercase().as_str())
}

/// `host:port` in lower case, without the dot at the end of the host.
fn folded_base_uri(uri: &str) -> String {
    let port = &extract_base_uri(uri)[written_host(uri).len()..];
    format!("{}{port}", host_of(uri)).to_ascii_lowercase()
}

/// Extract the `host:port` substring from a URI (or just the host, when the
/// URI carries no port), without the scheme, userinfo, or path.
///
/// Returns `""` for a relative URI.
fn extract_base_uri(uri: &str) -> &str {
    let after_scheme = match uri.split_once("://") {
        Some((_, rest)) => rest,
        None => return "",
    };

    let base = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    match base.rsplit_once('@') {
        Some((_userinfo, host_port)) => host_port,
        None => base,
    }
}

/// Extract the host from a URI, without the scheme, userinfo, port, or path, and without the dot
/// that can end a full DNS name.
///
/// Returns `""` for a relative URI, which is never reflexive -- so relative
/// targets keep behaving exactly as they do today.
pub fn host_of(uri: &str) -> &str {
    written_host(uri).trim_end_matches('.')
}

/// [`host_of`] with the dot at its end.
pub(super) fn written_host(uri: &str) -> &str {
    let host_port = extract_base_uri(uri);

    // An IPv6 literal is bracketed, and its colons are not port separators.
    if host_port.starts_with('[') {
        return match host_port.find(']') {
            Some(end) => &host_port[..=end],
            None => host_port,
        };
    }

    match host_port.split_once(':') {
        Some((host, _port)) => host,
        None => host_port,
    }
}

/// The port written in a URI; `None` for a missing or unknown one.
pub fn port_of(uri: &str) -> Option<&str> {
    extract_base_uri(uri)[written_host(uri).len()..]
        .strip_prefix(':')
        .filter(|port| port.parse::<u16>().is_ok())
}

/// Is this a liveness or health probe?
///
/// Language-agnostic. Works on a bare path or a full URL, since it looks at the
/// last segment either way.
fn is_health_path(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    if path.split('/').any(|seg| seg == "actuator") {
        return true;
    }
    let last = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    HEALTH_SEGMENTS.contains(&last)
}
