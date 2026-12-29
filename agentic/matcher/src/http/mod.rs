//! HTTP adapter: REST call -> endpoint candidates by path segment unification.
//! Copied from `synthesizer/src/sdg/matching.rs`; free to diverge.

mod hosts;
mod pattern;
mod segments;

use std::collections::BTreeSet;

use agentic_models::{Address, CodeElement, ConnectionPoint, Fact, FactId, InteractionKind};
use agentic_tools::address_key;
use models::HttpMethod;
use models::interaction_kind::{InteractionSignals, classify, is_reflexive};
use models::path_variables::fits_unknown_better;

use crate::services::Services;
pub use pattern::{covers, is_literal};
use segments::{
    has_evidence, has_word_evidence, is_var, literals, match_tag, segments, tail, unifies,
};

/// How a candidate was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchTag {
    /// All segments literal and equal.
    Exact,
    /// Same length, at least one variable segment.
    Template,
    /// Matched on a trailing run of segments only.
    Suffix,
}

impl MatchTag {
    pub fn name(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Template => "template",
            Self::Suffix => "suffix",
        }
    }
}

/// The runtime fact behind a static link: `<service> | <address> <- <target>`.
pub fn static_fact(tag: MatchTag, receiver: &ConnectionPoint, target: &str) -> Fact {
    Fact {
        id: FactId("f1".into()),
        tool: "static".into(),
        args: tag.name().into(),
        text: format!(
            "{} | {} <- {target}",
            receiver.service.0,
            address_key(&receiver.address)
        ),
    }
}

/// Endpoints `call` can reach, deterministic order (service name, uri).
pub fn candidates<'a>(
    call: &ConnectionPoint,
    target: &str,
    endpoints: &[&'a ConnectionPoint],
    services: &Services,
) -> Vec<(&'a ConnectionPoint, MatchTag)> {
    let (scope, host_known) = scope(call, target, endpoints, services);
    let c = segments(target);
    let leading_hole = !target.contains("://") && c.first().is_some_and(|s| is_var(s));
    let is_rooted = leading_hole && target.starts_with('/');

    // One endpoint per handler: several applications can serve it.
    let mut bare_seen = BTreeSet::new();
    let mut found: Vec<Found> = scope
        .iter()
        .filter_map(|e| {
            let (full, bare) = ((Some(segments(path(e))), false), (bare_segments(e), true));
            // A leading hole can hold the application path.
            let forms = if leading_hole {
                [bare, full]
            } else {
                [full, bare]
            };
            let (tag, s, is_bare) = forms.into_iter().find_map(|(s, is_bare)| {
                let s = s?;
                // `/order-items-{a}/lines` starts with a word, not with the base url.
                if is_rooted && s.len() >= c.len() && !unifies(&c, tail(&s, c.len())) {
                    return None;
                }
                Some((match_tag(&c, &s, leading_hole, host_known)?, s, is_bare))
            })?;
            let handler = (&e.service, e.element.file(), e.element.function_name());
            let is_new = !is_bare || bare_seen.insert((handler, s.clone()));
            is_new.then_some((*e, tag, s))
        })
        .collect();
    let is_sure = |s: &[&str]| has_evidence(&c, s, host_known);
    let any_sure = found.iter().any(|(_, _, s)| is_sure(s));
    found.retain(|(_, _, s)| is_sure(s) || !any_sure && has_word_evidence(&c, s));

    // A leading hole stands for the base url, not for an unknown value.
    let values = &c[usize::from(leading_hole)..];
    let mut kept = drop_dominated(values, drop_suffix_if_full(found));
    kept.sort_by(|(a, _), (b, _)| sort_key(a).cmp(&sort_key(b)));
    kept
}

/// Candidate with its tag and endpoint path segments.
type Found<'a, 's> = (&'a ConnectionPoint, MatchTag, Vec<&'s str>);

/// Endpoints with the method of `call`, if it is known, in the services `call` can reach; true when its host limits them.
fn scope<'a>(
    call: &ConnectionPoint,
    target: &str,
    endpoints: &[&'a ConnectionPoint],
    services: &Services,
) -> (Vec<&'a ConnectionPoint>, bool) {
    let own = &call.service;

    let same_method = || {
        endpoints
            .iter()
            .copied()
            .filter(|e| method(call).is_none() || method(e) == method(call))
            // Unassigned receivers have no service to link to, as for RPC and channels.
            .filter(|e| !e.service.0.is_empty())
    };

    if hosts::is_glued(target, own, services) {
        (vec![], true)
    } else if is_reflexive(target, services.urls(own, target), services.all_urls()) {
        (same_method().filter(|e| e.service == *own).collect(), true)
    } else if let Some(limit) = hosts::limit(call, target, services) {
        let is_in = |e: &&ConnectionPoint| limit.contains(e.service.0.as_str());
        (same_method().filter(is_in).collect(), true)
    } else {
        (same_method().filter(|e| e.service != *own).collect(), false)
    }
}

/// Drops Suffix matches when any Exact or Template match exists.
fn drop_suffix_if_full<'a, 's>(mut found: Vec<Found<'a, 's>>) -> Vec<Found<'a, 's>> {
    if found.iter().any(|(_, t, _)| *t != MatchTag::Suffix) {
        found.retain(|(_, t, _)| *t != MatchTag::Suffix);
    }
    found
}

/// Drops candidates whose literal matches are a strict subset of another's, and those that fit the
/// unknown values of the call worse than another endpoint of their service.
fn drop_dominated<'a>(
    c: &[&str],
    found: Vec<Found<'a, '_>>,
) -> Vec<(&'a ConnectionPoint, MatchTag)> {
    // ponytail: O(n^2) dominance scan, fine for per-call candidate counts.
    let lits: Vec<BTreeSet<usize>> = found.iter().map(|(_, _, s)| literals(c, s)).collect();
    found
        .iter()
        .zip(&lits)
        .filter(|(_, b)| !lits.iter().any(|a| a.is_superset(b) && a != *b))
        .filter(|((e, _, s), _)| {
            let mut own = found.iter().filter(|(o, _, _)| o.service == e.service);
            !own.any(|(_, _, o)| fits_unknown_better(c, o, s))
        })
        .map(|((e, t, _), _)| (*e, *t))
        .collect()
}

/// Deterministic ordering key for a candidate.
fn sort_key(e: &ConnectionPoint) -> (&str, &str, &str, &str) {
    (
        &e.service.0,
        path(e),
        e.element.function_name(),
        e.element.file(),
    )
}

pub fn method(p: &ConnectionPoint) -> Option<HttpMethod> {
    match &p.address {
        Address::Http { method, .. } => *method,
        _ => None,
    }
}

/// The address path: an endpoint's uri, a call's path without host.
pub fn path(p: &ConnectionPoint) -> &str {
    match &p.address {
        Address::Http { path, .. } => path,
        _ => "",
    }
}

/// Path segments of an endpoint without the path of its application, if it has one.
fn bare_segments(e: &ConnectionPoint) -> Option<Vec<&str>> {
    match &e.element {
        CodeElement::Endpoint(endpoint) => endpoint.bare_uri.as_deref().map(segments),
        _ => None,
    }
}

/// Copy of synthesizer `request_kind`: classify by the matched endpoint's
/// path, falling back to the call target when there is none.
pub fn request_kind(
    call: &ConnectionPoint,
    target: &str,
    receiver: Option<&ConnectionPoint>,
    services: &Services,
) -> InteractionKind {
    let endpoint_uri = receiver.map_or("", path);
    let target_path = if endpoint_uri.is_empty() {
        target
    } else {
        endpoint_uri
    };
    let kind = classify(
        &InteractionSignals {
            caller_file: call.element.file(),
            target_path,
            target_uri: target,
        },
        services.urls(&call.service, target),
        services.all_urls(),
    );
    // A service can call itself by a name that is in no url.
    match receiver {
        Some(r) if r.service == call.service && kind != InteractionKind::TestOrigin => {
            InteractionKind::Reflexive
        }
        _ => kind,
    }
}

#[cfg(test)]
mod tests;
