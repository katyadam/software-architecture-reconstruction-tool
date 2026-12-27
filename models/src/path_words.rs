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

/// False if the known text of two segments, one of them with a hole, shows that they differ:
/// `order-items-{a}` can be `order-items-5`, but not `order`, and `{a}.json` not `{b}.xml`.
pub fn can_be_equal(x: &str, y: &str) -> bool {
    let ((x1, x2), (y1, y2)) = (known_ends(x), known_ends(y));
    // Text of a segment without holes is all there is.
    let has_room =
        |seg, start: &str, end: &str| known(seg).is_empty() || seg.len() >= start.len() + end.len();
    has_room(x, y1, y2)
        && has_room(y, x1, x2)
        && x1.bytes().zip(y1.bytes()).all(is_same_letter)
        && x2.bytes().rev().zip(y2.bytes().rev()).all(is_same_letter)
}

fn is_same_letter((a, b): (u8, u8)) -> bool {
    a.eq_ignore_ascii_case(&b)
}

/// `ends` as far as they are known. A hole after a whole word or another hole can hold more path,
/// `shop{path}` for `shop/orders`: then the start can belong to an earlier segment.
fn known_ends(seg: &str) -> (&str, &str) {
    let (start, end) = ends(seg);
    let is_end = |c: char| c.is_alphanumeric() || c == '}';
    let mut holes = seg.match_indices('{');
    let holds_path = holes.any(|(i, _)| seg[..i].ends_with(is_end));
    (if holds_path { "" } else { known(start) }, known(end))
}

/// `text`, or nothing if it is more than plain text: `:id`, `*`, `a%20b`, `&page=1` after a query.
fn known(text: &str) -> &str {
    let is_plain = |c: char| c.is_alphanumeric() || "-_.~".contains(c);
    if text.chars().all(is_plain) { text } else { "" }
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

#[cfg(test)]
mod tests {
    use super::can_be_equal;

    #[test]
    fn known_text_tells_segments_apart() {
        for (x, y) in [
            ("order-items-{a}", "order"),
            ("order-items-{a}", "order-lines"),
            ("{a}.json", "list"),
            ("{a}.json", "{b}.xml"),
            ("user-{a}", "order-{b}"),
            // The text before and after the hole overlaps.
            ("a-{x}-a", "a-a"),
            ("größe-{a}", "grüße-{b}"),
        ] {
            assert!(!can_be_equal(x, y), "{x} {y}");
            assert!(!can_be_equal(y, x), "{y} {x}");
        }
    }

    #[test]
    fn segments_that_can_be_equal() {
        for (x, y) in [
            ("order-items-{a}", "order-items-all"),
            ("order-{a}", "order-items-{b}"),
            ("order-{a}", "{b}-lines"),
            ("{a}.json", "all.json"),
            ("a-{x}-a", "a--a"),
            ("Order-{a}", "order-5"),
            // Nothing, a query or more path in the hole.
            ("order{path}", "order"),
            ("order{path}", "lines"),
            ("user-{id}{path}", "lines"),
            ("order{query}&page=1", "order"),
            // Variables and wildcards of frameworks.
            ("order-{a}", "{b}"),
            ("order-{a}", ":id"),
            ("order-{a}", "<int:id>"),
            ("order-{a}", "*"),
            ("order-{a}", "**"),
            ("order-{a}", "{id:[a-z]{2}[0-9]+}"),
            ("order-{a}", "{path:.*"),
            // Encoded text.
            ("my%20order-{a}", "my order-5"),
        ] {
            assert!(can_be_equal(x, y), "{x} {y}");
            assert!(can_be_equal(y, x), "{y} {x}");
        }
    }
}
