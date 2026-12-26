use std::collections::{BTreeMap, HashMap};

use log::info;
use models::{
    HttpMethod, ParsedCallable, RestCall,
    ir::{
        ast::Expr,
        origins::{Element, Files, Found, Origin, Site, add, join_sites, merge},
        project::{ProjectIR, TypedFileRecord},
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
    request_methods::{settled, with_methods},
    values::{evaluations::Evaluations, object_origins::origins_of, path_values::PathValues},
};

/// Residual operand -> rendered binding at the call, e.g. `self._mds_url` -> `settings.mds_url`.
pub type OperandBindings = BTreeMap<String, String>;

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
    let files = &project_ir.files;
    let evaluations =
        Evaluations::new(files, &global_callables, &env_of, external_constants, false);

    let passed = PassedValues::new(&evaluations, Callers::new(project_ir), &merged_enums);
    let with_calls = files.iter().filter(|f| !f.raw_restcalls.is_empty());
    let calls = with_calls.flat_map(|file| {
        let calls = evaluate_file_restcalls(file, &values, &passed).into_iter();
        file.raw_restcalls.iter().zip(calls)
    });
    // A call is known to lead to another request only when that one is evaluated.
    let calls: Vec<_> = calls.collect();
    let calls = calls.into_iter().map(|(raw, mut call)| {
        call.done_in = passed.done_in(&call.file, raw, raw.offset);
        call
    });
    if by_service {
        return join_sites(calls);
    }
    let calls = calls.filter(|call| !call.done_in.iter().any(|(file, _)| *file == call.file));
    join_sites(calls.map(|mut call| {
        if !call.passed.is_empty() {
            call.found.clear();
        }
        call
    }))
}

/// The results for each call of `file`.
fn evaluate_file_restcalls<'a>(
    file: &'a TypedFileRecord,
    values: &PathValues<'a>,
    passed: &PassedValues<'_, 'a>,
) -> Vec<Element<Evaluated>> {
    let files = &values.project_ir.files;
    let (evaluations, enums) = (passed.evaluations, passed.enums);
    let Some(evaluation) = evaluations.open(file) else {
        return vec![];
    };
    let functions = file.raw_restcalls.iter().map(|c| c.function_hash.as_str());
    let objects = evaluations.objects_of(file, &functions.collect::<Vec<_>>(), false);
    let no_object = [(Object::new(), vec![Files::new()])];

    file.raw_restcalls
        .iter()
        .map(|call| {
            let mut restcall = values.with_target(call);
            let evaluator = evaluation.evaluator;
            let operands = evaluator.call_operands(&restcall, file, files);
            let objects = objects.get(&call.function_hash);
            let objects = objects.map_or(&no_object[..], |objects| objects);
            let mut with_holes = restcall.clone();
            with_holes.target_uri = evaluator.with_holes(&restcall.target_uri);
            if call.http_method == HttpMethod::Unknown {
                // It needs a known host, and the name of a variable is none.
                restcall.clone_from(&with_holes);
            }
            let evaluate = |object: &Object| {
                let at = (call.offset, object, None);
                evaluate_single_restcall(&restcall, at, &operands, &evaluation, enums)
            };
            let found = found_on(objects, &evaluate);
            let evaluate_passed = |object: &Object, function: &ParsedCallable| {
                let at = (call.offset, object, Some(function));
                evaluate_single_restcall(&with_holes, at, &operands, &evaluation, enums)
            };
            let function = (file, call.function_hash.as_str());
            let target = std::slice::from_ref(&call.target_uri);
            let from = (function, target);
            let passed = passed_on(from, objects, passed, &evaluate, &evaluate_passed);
            element_of(file, passed, found)
        })
        .collect()
}

/// The results with the values that callers of the function `hash` pass, else with those that callers
/// of a function around it pass, and without if they are no URL. `target`: the source of the URL.
fn passed_on<'a>(
    ((file, hash), target): ((&'a TypedFileRecord, &str), &[String]),
    objects: &[MadeObject],
    passed: &PassedValues<'_, 'a>,
    evaluate: &dyn Fn(&Object) -> Vec<Evaluated>,
    evaluate_passed: &dyn Fn(&Object, &ParsedCallable) -> Vec<Evaluated>,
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
    let mut results = passed.follow((file, hash), target, objects, &[], &evaluate_with);
    for function in around {
        // ponytail: values of one function only, as those of two need not belong together.
        if results.iter().any(|((_, is_passed), _)| *is_passed) {
            break;
        }
        let found = passed.follow((file, function), target, objects, &[], &evaluate_with);
        if !found.is_empty() {
            results = found;
        }
    }
    let mut found = Vec::new();
    for ((call, is_passed), routes) in results {
        let Some(call) = settled(call) else {
            continue;
        };
        if is_passed {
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
    evaluate: &dyn Fn(&Object) -> Vec<Evaluated>,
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
    evaluation: &FileEvaluation<'_>,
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
    let methods = evaluation
        .evaluator
        .method_texts(restcall, &analysis, merged_enums);
    with_methods(with_bindings(restcall, uris, &analysis.final_env), &methods)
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

/// Operands are read off the template, not the residual: residual text is
/// language-specific (Python drops `+`, f-strings keep `{var}`).
/// Literal-bound operands were resolved, so they are skipped.
fn operand_bindings(template: &str, env: &Env) -> OperandBindings {
    template
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .map(|token| token.trim_end_matches(".value"))
        .filter_map(|token| match env.get(token)? {
            (_, Expr::Literal(_)) => None,
            (dtype, expr) => Some((token.to_string(), render_binding(token, dtype, expr))),
        })
        .collect()
}

/// `url` bound to itself -> `unresolved: str`; else the expression, plus type.
fn render_binding(name: &str, dtype: &Option<String>, expr: &Expr) -> String {
    let value = match expr {
        Expr::Var(v) if v == name => "unresolved".to_string(),
        e => render_expr(e),
    };
    match dtype {
        Some(t) => format!("{value}: {t}"),
        None => value,
    }
}

fn render_expr(expr: &Expr) -> String {
    match expr {
        Expr::Literal(s) => format!("{s:?}"),
        Expr::Var(v) => v.clone(),
        Expr::Concat(a, b) => format!("{} + {}", render_expr(a), render_expr(b)),
        Expr::StructLiteral { type_name, .. } => {
            format!("{}{{..}}", type_name.as_deref().unwrap_or_default())
        }
        Expr::Call {
            name,
            receiver,
            args,
        } => {
            let args: Vec<String> = args.iter().map(render_expr).collect();
            match receiver {
                Some(r) => format!("{}.{name}({})", render_expr(r), args.join(", ")),
                None => format!("{name}({})", args.join(", ")),
            }
        }
        Expr::Empty => "?".to_string(),
        Expr::Joined { vals } => vals.iter().map(render_expr).collect::<Vec<_>>().join(" | "),
        Expr::Attr { object, field } => format!("{}.{field}", render_expr(object)),
    }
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

    #[test]
    fn operand_bindings_render_non_literal_operands() {
        let env: Env = HashMap::from([
            (
                "self._mds_url".to_string(),
                (
                    None,
                    Expr::Attr {
                        object: Box::new(Expr::Var("settings".to_string())),
                        field: "mds_url".to_string(),
                    },
                ),
            ),
            (
                "case_id".to_string(),
                (Some("str".to_string()), Expr::Var("case_id".to_string())),
            ),
            (
                "PREFIX".to_string(),
                (None, Expr::Literal("/v1".to_string())),
            ),
        ]);

        let bindings = operand_bindings("self._mds_url + PREFIX + \"/cases/\" + case_id", &env);

        assert_eq!(
            bindings,
            OperandBindings::from([
                ("case_id".to_string(), "unresolved: str".to_string()),
                ("self._mds_url".to_string(), "settings.mds_url".to_string()),
            ])
        );
    }
}
