//! Path pattern of a gateway route -> the endpoints it covers.

use agentic_models::ConnectionPoint;

use super::segments::{has_evidence, is_var, segments, unifies};
use super::{bare_segments, path};

/// Whether the path of `endpoint` is one that the route pattern covers, with the evidence that
/// a REST call needs: for an unknown host `/**` or `/{version}/**` alone covers nothing.
pub fn covers(pattern: &str, endpoint: &ConnectionPoint, host_known: bool) -> bool {
    let covers = |s| covers_segments(pattern, s, host_known);
    covers(segments(path(endpoint))) || bare_segments(endpoint).is_some_and(covers)
}

pub fn is_literal(path: &str) -> bool {
    !segments(path).into_iter().any(is_var)
}

fn covers_segments(pattern: &str, mut s: Vec<&str>, host_known: bool) -> bool {
    let mut c = segments(pattern);
    // `/**` and `/{*rest}` stand for everything below.
    if c.pop_if(|last| *last == "**" || last.starts_with("{*"))
        .is_some()
    {
        s.truncate(c.len());
    }
    unifies(&c, &s) && has_evidence(&c, &s, host_known)
}
