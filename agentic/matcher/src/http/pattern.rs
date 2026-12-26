//! Path pattern of a gateway route -> the endpoints it covers.

use agentic_models::ConnectionPoint;

use super::segments::{has_evidence, segments, unifies};
use super::served_segments;

/// Whether the path of `endpoint` is one that the route pattern covers, with the evidence that
/// a call to an unknown host needs: `/**` or `/{version}/**` alone covers nothing.
pub fn covers(pattern: &str, endpoint: &ConnectionPoint) -> bool {
    let served = served_segments(endpoint);
    served.into_iter().any(|s| covers_segments(pattern, s))
}

fn covers_segments(pattern: &str, mut s: Vec<&str>) -> bool {
    let mut c = segments(pattern);
    // `/**` and `/{*rest}` stand for everything below.
    if c.pop_if(|last| *last == "**" || last.starts_with("{*"))
        .is_some()
    {
        s.truncate(c.len());
    }
    unifies(&c, &s) && has_evidence(&c, &s, false)
}
