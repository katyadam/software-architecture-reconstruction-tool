//! The results of a call on the objects and with the values of callers, with where they come from.

use std::collections::BTreeSet;

use models::{
    ParsedCallable, RestCall,
    interaction_kind::host_of,
    ir::{
        origins::{Element, Files, Found, Origin, add, merge},
        project::TypedFileRecord,
    },
};
use statix::objects::{MadeObject, Object};

use crate::pipeline::pass3::{
    callers::{argument_texts::text_of, passed_values::PassedValues},
    captured::functions_around,
    http_methods::UNKNOWN_METHOD,
    restcalls::Evaluated,
    values::object_origins::origins_of,
};

pub(super) type Evaluate<'e> = &'e dyn Fn(&Object) -> Vec<Evaluated>;
/// With the values that a caller passes.
pub(super) type EvaluatePassed<'e> = &'e dyn Fn(&Object, &ParsedCallable) -> Vec<Evaluated>;
pub(super) type Settle<'e> = &'e dyn Fn(Evaluated) -> Option<Evaluated>;

/// The results with the values that callers of the function `hash` pass, else with those that callers
/// of a function around it pass, and without if they are no URL. `sources`: those of URL and method.
pub(super) fn passed_on<'a>(
    ((file, hash), sources): ((&'a TypedFileRecord, &str), &[String]),
    objects: &[MadeObject],
    passed: &PassedValues<'_, 'a>,
    (evaluate, evaluate_passed, settled): (Evaluate<'_>, EvaluatePassed<'_>, Settle<'_>),
) -> Vec<(Evaluated, Vec<Files>)> {
    let evaluate_with = |object: &Object, variant: Option<&ParsedCallable>| {
        let mut calls = variant.map_or_else(Vec::new, |f| evaluate_passed(object, f));
        // Any other text is no URL: `cache.get(key)`.
        calls.retain(|(call, _)| call.target_uri.contains('/'));
        for (call, _) in &mut calls {
            call.target_uri = text_of(&call.target_uri);
        }
        let is_passed = !calls.is_empty();
        let calls = if is_passed { calls } else { evaluate(object) };
        let calls = calls.into_iter().map(|call| (call, is_passed));
        calls.collect()
    };
    let around = functions_around(hash, &file.callables);
    let around = around.map(|(outer, _)| outer.metadata.hash.as_str());
    let mut results = passed.follow((file, hash), sources, objects, &[], &evaluate_with);
    for function in around {
        // ponytail: values of one function only, as those of two need not belong together.
        if results.iter().any(|((_, is_passed), _)| *is_passed) {
            break;
        }
        let found = passed.follow((file, function), sources, objects, &[], &evaluate_with);
        if !found.is_empty() {
            results = found;
        }
    }
    let mut found = Vec::new();
    for ((call, is_passed), routes) in results {
        let Some(call) = settled(call) else {
            continue;
        };
        if is_passed && !call.1.contains_key(UNKNOWN_METHOD) {
            passed.remember(&file.file_path, &routes);
        }
        let files = routes.into_iter().map(|route| route.files).collect();
        add(&mut found, call, files);
    }
    found
}

/// The first name of the host of `call`: a port or domain beside it leads nowhere else.
pub(super) fn known_host(call: &RestCall) -> String {
    let host = host_of(&call.target_uri);
    let name = host.split(['.', '{', '}']).next();
    name.unwrap_or(host).to_string()
}

/// The results on each of `objects`, with where they come from. `given`: the hosts,
/// see [`known_host`], that the makers of an object give.
pub(super) fn found_on(
    objects: &[MadeObject],
    given: &dyn Fn(&MadeObject) -> BTreeSet<String>,
    evaluate: Evaluate<'_>,
    settled: Settle<'_>,
) -> Found<Evaluated> {
    let mut found: Found<Evaluated> = Vec::new();
    for made in objects {
        let calls = evaluate(&made.0);
        let origins = origins_of(&calls, made, objects, evaluate);
        let given = given(made);
        let before = found.len();
        for result in calls {
            let mut origins = origins.clone();
            let is_given = given.contains(&known_host(&result.0));
            origins.iter_mut().for_each(|o| o.is_given = is_given);
            let mut others = found[..before].iter_mut();
            match others.find(|(other, _)| !made.0.is_empty() && *other == result) {
                Some((_, known)) => merge(known, origins),
                None => found.push((result, origins)),
            }
        }
    }
    let mut results = Vec::new();
    for (call, origins) in found {
        if let Some(call) = settled(call) {
            add(&mut results, call, origins);
        }
    }
    results
}

/// `passed`: the results for the values of callers, with the files that give them. `found`: those
/// without them, which count if there are no others.
pub(super) fn element_of(
    file: &TypedFileRecord,
    passed: Vec<(Evaluated, Vec<Files>)>,
    found: Found<Evaluated>,
) -> Element<Evaluated> {
    let is_new = passed
        .iter()
        .any(|(call, _)| !found.iter().any(|(old, _)| old == call));
    let is_outside = |files: &Files| files.iter().any(|path| *path != file.file_path);
    let is_shared = passed.iter().flat_map(|(_, files)| files).any(is_outside);
    // Without the values of callers.
    let own = found.iter().filter(|(_, o)| !o.iter().any(|o| o.is_given));
    let own: BTreeSet<_> = own.map(|((call, _), _)| known_host(call)).collect();
    let with_origins = |(call, files): (Evaluated, Vec<Files>)| {
        let is_given = !own.contains(&known_host(&call.0));
        let origins = files.into_iter().map(|files| Origin {
            files,
            is_known: true,
            is_given,
        });
        (call, origins.collect())
    };
    let passed = passed.into_iter().filter(|_| is_new);
    Element {
        file: file.file_path.clone(),
        passed: passed.map(with_origins).collect(),
        found: if is_new && !is_shared { vec![] } else { found },
        done_in: vec![],
    }
}
