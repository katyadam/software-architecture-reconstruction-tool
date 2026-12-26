use std::collections::HashMap;

use log::info;
use models::{
    HttpMethod, ParsedCallable, RestCall,
    ir::{
        ast::Expr,
        origins::{Element, Files, Found, Origin, Site, add, join_sites, merge},
        project::{ProjectIR, Sited, TypedFileRecord},
    },
};
use statix::{
    callables::IndexedCallables,
    objects::{MadeObject, Object},
    symbolic::AnalysisResult,
};

use crate::pipeline::pass3::{
    callables::{FileEvaluation, build_merged_enums},
    callers::{argument_texts::text_of, call_sites::Callers, passed_values::PassedValues},
    captured::functions_around,
    environment::{
        env_lookups::mark_unknown,
        file_env::{ConstantsEnv, Env, build_file_env},
        pass_module::PerFileModuleConsts,
    },
    http_methods::{MethodArgument, UNKNOWN_METHOD, known_calls, without_methods},
    operand_bindings::{OperandBindings, operand_bindings},
    values::{evaluations::Evaluations, object_origins::origins_of, path_values::PathValues},
};

/// A result for a call in the source.
pub(super) type Evaluated = (RestCall, OperandBindings);

/// Bindings are empty unless the output is a residual. `by_service`: also the results for a
/// service that shares a function whose other callers are known.
pub(super) fn evaluate_restcalls(
    project_ir: &ProjectIR,
    external_constants: &HashMap<String, String>,
    per_file_attrs: &HashMap<String, HashMap<String, String>>,
    per_file_module_consts: &PerFileModuleConsts,
    by_service: bool,
) -> (Vec<Evaluated>, Vec<Site>) {
    let merged_enums = build_merged_enums(&project_ir.files);
    let constants_env = ConstantsEnv::new(&project_ir.constants, external_constants);
    let global_callables = IndexedCallables::new(&project_ir.callable_map);
    // No envs: only languages with a constant rule write `uri_parts`.
    let values = PathValues::new(project_ir, external_constants, HashMap::new());
    let (attrs, consts) = (per_file_attrs, per_file_module_consts);
    let env_of = |file: &TypedFileRecord| {
        let mut env = build_file_env(file, project_ir, &constants_env, attrs, consts);
        mark_unknown(&mut env, file, &constants_env.lookups);
        env
    };
    let sure_env = |file: &TypedFileRecord| without_methods(env_of(file));
    let (files, constants) = (&project_ir.files, external_constants);
    let evaluations = Evaluations::new(files, &global_callables, &env_of, constants, false);
    // Opens a file only for a call that gets its HTTP method from a value.
    let sure = Evaluations::new(files, &global_callables, &sure_env, constants, true);

    let callers = Callers::new(project_ir);
    let passed = PassedValues::new(&evaluations, &callers, &merged_enums);
    let sure = PassedValues::new(&sure, &callers, &merged_enums);
    let with_calls = files.iter().filter(|f| !f.raw_restcalls.is_empty());
    let calls = with_calls.flat_map(|file| {
        let calls = evaluate_file_restcalls(file, &values, &passed, &sure).into_iter();
        file.raw_restcalls.iter().zip(calls)
    });
    // A call is known to lead to another request only when that one is evaluated.
    let calls: Vec<_> = calls.collect();
    let calls = calls.into_iter().map(|(raw, mut call)| {
        call.done_in = passed.done_in(&call.file, raw, raw.offset);
        (call.done_in).extend(sure.done_in(&call.file, raw, raw.offset));
        call
    });
    if by_service {
        return join_sites(calls);
    }
    let calls = calls.filter(|call| !call.done_in.iter().any(|(file, _)| *file == call.file));
    join_sites(calls.map(only_passed))
}

fn only_passed(mut call: Element<Evaluated>) -> Element<Evaluated> {
    if !call.passed.is_empty() {
        call.found.clear();
    }
    call
}

/// The results for each call of `file`. `sure`: for the calls with an open HTTP method.
fn evaluate_file_restcalls<'a>(
    file: &'a TypedFileRecord,
    values: &PathValues<'a>,
    passed: &PassedValues<'_, 'a>,
    sure: &PassedValues<'_, 'a>,
) -> Vec<Element<Evaluated>> {
    let Some(evaluation) = passed.evaluations.open(file) else {
        return vec![];
    };
    let calls = file.raw_restcalls.iter().map(|call| {
        let restcall = Sited {
            item: values.with_target(call),
            offset: call.offset,
        };
        match call.http_method {
            HttpMethod::Unknown => {
                let calls = evaluate_open_call(file, restcall, &evaluation, (passed, sure));
                calls.unwrap_or_else(|| element_of(file, vec![], vec![]))
            }
            _ => evaluate_call(file, &restcall, passed, (&evaluation, None)),
        }
    });
    calls.collect()
}

/// The results for `restcall`, which gets its HTTP method from a value; `None` if nothing gives it.
/// `sure`: the values for a language that keeps no unknown method.
fn evaluate_open_call<'a>(
    file: &'a TypedFileRecord,
    mut restcall: Sited<RestCall>,
    evaluation: &FileEvaluation<'a>,
    (passed, sure): (&PassedValues<'_, 'a>, &PassedValues<'_, 'a>),
) -> Option<Element<Evaluated>> {
    let (source, if_unknown) = evaluation.evaluator.open_method(&restcall)?;
    let keeps_unknown = if_unknown == Some(HttpMethod::Unknown);
    let values = if keeps_unknown { passed } else { sure };
    let argument = (&*source, keeps_unknown);
    let method = MethodArgument::new(argument, &restcall, file, values.evaluations)?;
    let by_value = evaluate_call(file, &restcall, values, (&method.evaluation, Some(&method)));
    if keeps_unknown {
        return Some(by_value);
    }
    Some(known_calls(by_value, if_unknown, |http_method| {
        restcall.item.http_method = http_method;
        evaluate_call(file, &restcall, passed, (evaluation, None))
    }))
}

/// How a call is evaluated: in its file, with its open HTTP method.
type Evaluation<'m, 'a> = (&'m FileEvaluation<'a>, Option<&'m MethodArgument<'a>>);

type Evaluate<'e> = &'e dyn Fn(&Object) -> Vec<Evaluated>;
/// With the values that a caller passes.
type EvaluatePassed<'e> = &'e dyn Fn(&Object, &ParsedCallable) -> Vec<Evaluated>;
type Settle<'e> = &'e dyn Fn(Evaluated) -> Option<Evaluated>;

/// The results for `restcall` in `file`.
fn evaluate_call<'a>(
    file: &'a TypedFileRecord,
    restcall: &Sited<RestCall>,
    passed: &PassedValues<'_, 'a>,
    evaluation: Evaluation<'_, 'a>,
) -> Element<Evaluated> {
    let (evaluator, enums) = (evaluation.0.evaluator, passed.enums);
    let operands = evaluator.call_operands(restcall, file, passed.evaluations.files);
    let hash = restcall.function_hash.as_str();
    let objects = passed.evaluations.seen_by(file, hash, false);
    let mut with_holes = restcall.item.clone();
    with_holes.target_uri = evaluator.with_holes(&restcall.target_uri);
    // An unknown method needs a known host, and the name of a variable is none.
    let is_open = restcall.http_method == HttpMethod::Unknown;
    let alone = if is_open { &with_holes } else { &restcall.item };
    let evaluate = |object: &Object| {
        let at = (restcall.offset, object, None);
        evaluate_single_restcall(alone, at, &operands, evaluation, enums)
    };
    let method = evaluation.1;
    // Which calls with an unknown method stay.
    let settled = |call: Evaluated| match method {
        Some(method) => method.settled(call),
        None => Some(call),
    };
    let found = found_on(&objects, &evaluate, &settled);
    let evaluate_passed = |object: &Object, function: &ParsedCallable| {
        let at = (restcall.offset, object, Some(function));
        evaluate_single_restcall(&with_holes, at, &operands, evaluation, enums)
    };
    let sources = [Some(&restcall.target_uri), method.map(|m| &m.source)];
    let sources: Vec<_> = sources.into_iter().flatten().cloned().collect();
    let evaluate = (&evaluate as _, &evaluate_passed as _, &settled as _);
    let passed = passed_on(((file, hash), &sources), &objects, passed, evaluate);
    element_of(file, passed, found)
}

/// The results with the values that callers of the function `hash` pass, else with those that callers
/// of a function around it pass, and without if they are no URL. `sources`: those of URL and method.
fn passed_on<'a>(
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

/// The results on each of `objects`, with where they come from.
fn found_on(
    objects: &[MadeObject],
    evaluate: Evaluate<'_>,
    settled: Settle<'_>,
) -> Found<Evaluated> {
    let mut found: Found<Evaluated> = Vec::new();
    for made in objects {
        let calls = evaluate(&made.0);
        let origins = origins_of(&calls, made, objects, evaluate);
        let before = found.len();
        for result in calls {
            let mut others = found[..before].iter_mut();
            match others.find(|(other, _)| !made.0.is_empty() && *other == result) {
                Some((_, known)) => merge(known, origins.clone()),
                None => found.push((result, origins.clone())),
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
fn element_of(
    file: &TypedFileRecord,
    passed: Vec<(Evaluated, Vec<Files>)>,
    found: Found<Evaluated>,
) -> Element<Evaluated> {
    let is_new = passed
        .iter()
        .any(|(call, _)| !found.iter().any(|(old, _)| old == call));
    let is_outside = |files: &Files| files.iter().any(|path| *path != file.file_path);
    let is_shared = passed.iter().flat_map(|(_, files)| files).any(is_outside);
    let known = |files: Files| Origin {
        files,
        is_known: true,
    };
    let origins = |files: Vec<Files>| files.into_iter().map(known).collect();
    let passed = passed.into_iter().filter(|_| is_new);
    Element {
        file: file.file_path.clone(),
        passed: passed.map(|(call, files)| (call, origins(files))).collect(),
        found: if is_new && !is_shared { vec![] } else { found },
        done_in: vec![],
    }
}

fn evaluate_single_restcall(
    restcall: &RestCall,
    (offset, object, variant): (Option<u32>, &Object, Option<&ParsedCallable>),
    operands: &[(String, Expr)],
    (evaluation, method): Evaluation<'_, '_>,
    merged_enums: &HashMap<String, Vec<String>>,
) -> Vec<Evaluated> {
    if restcall.function_name.is_empty() {
        return vec![(restcall.clone(), OperandBindings::new())];
    }
    let analysis = evaluation
        .at_call(
            (&restcall.function_name, &restcall.function_hash),
            variant,
            offset,
            operands,
            object,
        )
        .unwrap_or_else(|_| {
            // Symbolic evaluation needs the enclosing callable's env; when that
            // lookup fails (e.g. a Java test method absent from the callable map)
            // we can still resolve any part of the template that is a pure string
            // literal -- those need no env. Running `generate_uris` against the
            // file env strips inline-literal quotes and concatenates literal
            // parts (so `"http://x/" + "y"` -> `http://x/y`), resolves file-level
            // names, and leaves the remaining variables residual.
            // This prevents a fully-known literal URL from being misfiled as an
            // unresolved residual just because its quotes survived.
            info!(
                "Symbolic Evaluation for REST call with target url: {} failed -- resolving literals only",
                restcall.target_uri
            );
            AnalysisResult {
                return_value: Expr::Empty,
                final_env: evaluation.names_in(&restcall.function_hash, object, variant),
            }
        });
    let uris = evaluation
        .evaluator
        .generate_uris(&restcall.target_uri, &analysis, merged_enums);
    let calls = with_bindings(restcall, uris, &analysis.final_env);
    let Some(method) = method else {
        return calls;
    };
    let at = (restcall.target_uri.as_str(), &analysis.final_env);
    let is_passed = variant.is_some() || !object.is_empty();
    method.with_methods(calls, at, is_passed, merged_enums)
}

fn with_bindings(restcall: &RestCall, uris: Vec<String>, env: &Env) -> Vec<Evaluated> {
    uris.into_iter()
        .map(|uri| {
            let rc = restcall.clone_from_target_uri(&uri);
            let bindings = if is_restcall_evaluated_enough(&rc) == EvalState::NeedsResolution {
                operand_bindings(&restcall.target_uri, env)
            } else {
                OperandBindings::new()
            };
            (rc, bindings)
        })
        .collect()
}

#[derive(PartialEq, Eq)]
pub(super) enum EvalState {
    ResolvedURL,     // eval produced a concrete http... URL; skip resolution
    NeedsResolution, // non-empty residual eval did not turn into a URL; resolve it
    Junk,            // genuinely empty; nothing to resolve
}

/// Structural gate over a symbolically-evaluated `RestCall`.
///
/// A `RestCall` already IS an HTTP call (it carries `http_method`); any
/// non-empty residual that eval did not turn into an http URL is a real
/// residual the Phase 2 matcher should try, regardless of how it is named. The
/// only thing not worth forwarding is an empty `target_uri` -> there is nothing
/// to resolve.
pub(super) fn is_restcall_evaluated_enough(restcall: &RestCall) -> EvalState {
    if restcall.target_uri.is_empty() {
        EvalState::Junk
    } else if restcall.target_uri.starts_with("http") {
        EvalState::ResolvedURL
    } else {
        EvalState::NeedsResolution
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use models::source_code::SourceSpan;

    fn restcall(target_uri: &str) -> RestCall {
        RestCall {
            function_name: "do_call".to_string(),
            function_hash: "h1".to_string(),
            call_arguments: vec![],
            http_method: Default::default(),
            target_uri: target_uri.to_string(),
            file_path: "/proj/caller/client.py".to_string(),
            source_span: SourceSpan::new(0, 0),
            uri_parts: vec![],
        }
    }

    #[test]
    fn empty_target_uri_is_junk() {
        assert!(is_restcall_evaluated_enough(&restcall("")) == EvalState::Junk);
    }

    #[test]
    fn http_url_is_resolved() {
        assert!(
            is_restcall_evaluated_enough(&restcall("http://medical-data-service:8000/x"))
                == EvalState::ResolvedURL
        );
    }

    #[test]
    fn https_url_is_resolved() {
        assert!(
            is_restcall_evaluated_enough(&restcall("https://medical-data-service:8000/x"))
                == EvalState::ResolvedURL
        );
    }

    #[test]
    fn url_named_residual_needs_resolution() {
        // Was NeedsLLM under the old lexical gate; still forwarded.
        assert!(
            is_restcall_evaluated_enough(&restcall("self._mds_url + url"))
                == EvalState::NeedsResolution
        );
    }

    #[test]
    fn bare_path_param_needs_resolution() {
        // CRITICAL: under the OLD gate this was Junk -- the first `/`-segment
        // "case_id" carries no url/uri token -- and it is exactly a recovered
        // case. The structural gate now forwards it.
        assert!(is_restcall_evaluated_enough(&restcall("case_id")) == EvalState::NeedsResolution);
    }

    #[test]
    fn non_url_token_residual_needs_resolution() {
        // Another previously-Junk case: no url/uri token anywhere.
        assert!(
            is_restcall_evaluated_enough(&restcall("self._client_base + path"))
                == EvalState::NeedsResolution
        );
    }
}
