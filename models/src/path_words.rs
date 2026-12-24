//! Words in path segments, as evidence that a call belongs to an endpoint.

/// True when two segments that unify both have a word and can be equal:
/// `users{query}` and `users`, but not `user-{a}` and `order-{b}`.
pub fn shares_word(x: &str, y: &str) -> bool {
    let ((x1, x2), (y1, y2)) = (ends(x), ends(y));
    has_word(x)
        && has_word(y)
        && (x1.starts_with(y1) || y1.starts_with(x1))
        && (x2.ends_with(y2) || y2.ends_with(x2))
}

/// True when two segments that unify start with the same whole word, `users{query}` and `users`:
/// evidence without any other equal segment. Not `user{query}` and `users`, nor `v{n}` twice.
pub fn starts_with_same_word(x: &str, y: &str) -> bool {
    let (start, other) = (ends(x).0, ends(y).0);
    // A hole after `v` or `v1.` can complete a version.
    start.contains(char::is_alphanumeric)
        && start == other
        && !is_version(&format!("{start}0"))
        && shares_word(x, y)
}

/// Text before the first and after the last hole; a segment without holes is both.
fn ends(seg: &str) -> (&str, &str) {
    let before = seg.split('{').next().unwrap_or_default();
    let after = seg.rsplit('}').next().unwrap_or_default();
    (before, after)
}

/// True when `seg` has known text besides holes, and that text is no version or `:name`.
fn has_word(seg: &str) -> bool {
    let mut parts = seg.split('{');
    let mut known = parts.next().unwrap_or_default().to_string();
    known.extend(
        parts
            .filter_map(|p| p.rsplit_once('}'))
            .map(|(_, text)| text),
    );
    !known.is_empty() && !seg.starts_with(':') && !is_version(&known)
}

/// API version like `v1` or `v1.0`: names no service, any API can have it.
fn is_version(seg: &str) -> bool {
    seg.strip_prefix(['v', 'V']).is_some_and(|n| {
        n.starts_with(|c: char| c.is_ascii_digit())
            && n.chars().all(|c| c.is_ascii_digit() || c == '.')
    })
}
