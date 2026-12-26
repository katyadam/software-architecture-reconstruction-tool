//! Path pattern of a gateway route -> the endpoints it covers.

use agentic_models::ConnectionPoint;

use super::paths;
use super::segments::{has_evidence, segments, unifies};

/// Whether the path of `endpoint` is one that the route pattern covers, with the evidence that
/// a call to an unknown host needs: `/**` or `/{version}/**` alone covers nothing.
pub fn covers(pattern: &str, endpoint: &ConnectionPoint) -> bool {
    paths(endpoint).any(|path| covers_path(pattern, path))
}

fn covers_path(pattern: &str, path: &str) -> bool {
    let mut c = segments(pattern);
    let mut s = segments(path);
    // `/**` and `/{*rest}` stand for everything below.
    if c.pop_if(|last| *last == "**" || last.starts_with("{*"))
        .is_some()
    {
        s.truncate(c.len());
    }
    unifies(&c, &s) && has_evidence(&c, &s, false)
}
