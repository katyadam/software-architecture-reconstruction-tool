//! Path segment rules for candidate matching, copied from the synthesizer.

use std::collections::BTreeSet;

use models::path_words::{can_be_equal, shares_word, starts_with_same_word};

use super::MatchTag;

/// Tag for call segments `c` against endpoint segments `s`, `None` if they do not match.
pub(super) fn match_tag(
    c: &[&str],
    s: &[&str],
    leading_hole: bool,
    host_known: bool,
) -> Option<MatchTag> {
    if c.len() == s.len() && unifies(c, s) {
        if c.iter().chain(s).any(|x| is_var(x)) {
            Some(MatchTag::Template)
        } else {
            Some(MatchTag::Exact)
        }
    } else if (leading_hole && s.len() + 1 >= c.len() && unifies(&c[1..], tail(s, c.len() - 1)))
        // Lost router prefix, e.g. `app.mount("/v3")`.
        || (host_known && s.len() < c.len() && unifies(tail(c, s.len()), s))
    {
        Some(MatchTag::Suffix)
    } else {
        None
    }
}

/// False if no segment of `s` can be the first of `c`, in a path that starts with it:
/// `/order-items-{a}/lines` is not `/order/lines`. Its hole can hold more path.
pub(super) fn has_first(c: &[&str], s: &[&str]) -> bool {
    let extra = s.len().checked_sub(c.len());
    extra.is_none_or(|n| s[..=n].iter().any(|x| can_be_equal(c[0], x)))
}

/// True when some aligned position is literal on both sides; `{a}/{b}` unifies with anything.
/// With an unknown host, a word must agree too: any API can have the same version.
/// Two root paths are evidence too, once the host is known.
pub(super) fn has_evidence(c: &[&str], s: &[&str], host_known: bool) -> bool {
    let shared = literals(c, s);
    let mut pairs = c.iter().rev().zip(s.iter().rev());
    !shared.is_empty() && (host_known || pairs.any(|(x, y)| shares_word(x, y)))
        || (host_known && c.is_empty() && s.is_empty())
}

/// Weaker evidence, for a call without any other: the same word before a hole, `/users{query}` and
/// `/users`. Not in a first segment that stands for the base url.
pub(super) fn has_word_evidence(c: &[&str], s: &[&str]) -> bool {
    let base = usize::from(s.len() > c.len());
    let mut pairs = c.iter().skip(base).rev().zip(s.iter().rev());
    pairs.any(|(x, y)| starts_with_same_word(x, y))
}

/// Path segments without scheme, authority, query or fragment.
pub(super) fn segments(uri: &str) -> Vec<&str> {
    let path = uri.split(['?', '#']).next().unwrap_or_default();
    let path = match path.split_once("://") {
        Some((_, rest)) => rest.split_once('/').map_or("", |(_, p)| p),
        None => path,
    };
    path.split('/').filter(|s| !s.is_empty()).collect()
}

pub(super) fn is_var(seg: &str) -> bool {
    seg.contains('{') || seg.starts_with(':') || seg == "*" || seg == "**"
}

pub(super) fn unifies(a: &[&str], b: &[&str]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x == y || (is_var(x) || is_var(y)) && can_be_equal(x, y))
}

pub(super) fn tail<'s, 'a>(segs: &'s [&'a str], n: usize) -> &'s [&'a str] {
    &segs[segs.len().saturating_sub(n)..]
}

/// Positions, counted from the end, where both `c` and `s` are literal.
pub(super) fn literals(c: &[&str], s: &[&str]) -> BTreeSet<usize> {
    c.iter()
        .rev()
        .zip(s.iter().rev())
        .enumerate()
        .filter(|(_, (x, y))| !is_var(x) && !is_var(y))
        .map(|(i, _)| i)
        .collect()
}
