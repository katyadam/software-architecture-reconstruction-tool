//! Pass-module: propagate module-level assignments across files.
//!
//! Every Python file carries a synthetic `<module>` callable whose body is the
//! sequence of top-level statements. This pass runs `symbolic_evaluation_with_env`
//! on that callable (seeded with project constants, CLI overrides, and per-file
//! attribute defaults) and harvests any variable in the final env that reduced to
//! an `Expr::Literal`. Pass 3 then uses the per-file map to materialise imported
//! module constants in consumer files' evaluation environments.

use std::collections::{HashMap, HashSet};

use models::{
    ParsedCallable,
    ir::{
        ast::{CallableAst, Expr},
        project::ProjectIR,
    },
};
use statix::{
    callables::{IndexedCallables, LayeredCallables},
    symbolic_evaluation_with_env,
};

use crate::pipeline::{
    pass2::callables::mangle_callable_name,
    pass3::{
        callables::build_file_local_callables, constants::constants_to_env,
        language_backend::evaluation_for, pass_attr::PerFileAttrMap,
    },
};

/// Per-file module consts: for each evaluated file, the variables whose value
/// reduced to a non-empty literal after running its `<module>` callable.
///
/// Every file's evaluation is seeded with the same project-wide constants env
/// (plus that file's attribute defaults), so storing each file's full set of
/// literals would copy the seed once per file: O(files x constants), which ran
/// to tens of GB on large monorepos. Only the difference from the seed is stored
/// per file; [`Self::get`] adds the seed back, so lookups see the full set.
#[derive(Debug, Default)]
pub struct PerFileModuleConsts {
    base_env: Env,
    files: HashMap<String, ModuleConstsDelta>,
}

#[derive(Debug, Default)]
struct ModuleConstsDelta {
    /// Literals that are new or differ from the seed.
    changed: HashMap<String, String>,
    /// Seed literals that no longer reduce to a literal.
    removed: HashSet<String>,
}

impl PerFileModuleConsts {
    /// Literals of `file_path` that are new or changed relative to the seed env
    /// (project constants + the file's own attribute defaults). The unchanged
    /// rest is already present in any env built from that same seed.
    pub fn own_changed(&self, file_path: &str) -> Option<&HashMap<String, String>> {
        self.files.get(file_path).map(|delta| &delta.changed)
    }

    /// The literal value `name` has at the end of `file_path`'s module body.
    /// `per_file_attrs` must be the map `resolve_all` was given.
    pub fn get<'a>(
        &'a self,
        file_path: &str,
        name: &str,
        per_file_attrs: &'a PerFileAttrMap,
    ) -> Option<&'a str> {
        let delta = self.files.get(file_path)?;
        if delta.removed.contains(name) {
            return None;
        }
        if let Some(value) = delta.changed.get(name) {
            return Some(value);
        }
        seed_literal(&self.base_env, per_file_attrs.get(file_path), name)
    }
}

/// The non-empty literal `name` holds in a file's seed env (see `build_seed_env`).
fn seed_literal<'a>(
    base_env: &'a Env,
    file_attrs: Option<&'a HashMap<String, String>>,
    name: &str,
) -> Option<&'a str> {
    let value = match base_env.get(name) {
        Some((_, Expr::Literal(value))) => value,
        Some(_) => return None,
        None => file_attrs?.get(name)?,
    };
    (!value.is_empty()).then_some(value.as_str())
}

/// Synthetic callable name emitted by the Python extractor for the module
/// body. Angle brackets keep it distinct from any real identifier so it
/// cannot collide with a user-defined function, and let `pass3::evaluate`
/// filter it out of `EvaluatedIR.callables` before synthesis consumes it.
pub const MODULE_CALLABLE_NAME: &str = "<module>()";

type Env = HashMap<String, (Option<String>, Expr)>;

/// Evaluate every file's `<module>` callable and collect the literal-valued
/// bindings that survive.
///
/// The initial env for each file is:
/// 1. Project constants (from Pass 2).
/// 2. CLI `external_constants` (only fill gaps).
/// 3. Per-file attribute defaults from `pass_attr::resolve_all`.
///
/// Files whose language has no synthetic `<module>` callable simply contribute
/// no entry to the result.
/// TODO: currently this is a huge bottleneck - running symbolic evaluation on each file, and then on each restcall
pub fn resolve_all(
    project_ir: &ProjectIR,
    external_constants: &HashMap<String, String>,
    per_file_attrs: &PerFileAttrMap,
) -> PerFileModuleConsts {
    let base_env = build_base_env(project_ir, external_constants);
    let global_callables = IndexedCallables::new(&project_ir.callable_map);
    let mut files = HashMap::new();

    for file in &project_ir.files {
        let file_attrs = per_file_attrs.get(&file.file_path);
        let Some(final_env) = evaluate_module(file, &global_callables, &base_env, file_attrs)
        else {
            continue;
        };
        let delta = literal_delta(&final_env, &base_env, file_attrs);
        files.insert(file.file_path.clone(), delta);
    }

    PerFileModuleConsts { base_env, files }
}

/// Build the shared base env: project constants layered above CLI externals.
fn build_base_env(project_ir: &ProjectIR, external_constants: &HashMap<String, String>) -> Env {
    let mut env = constants_to_env(&project_ir.constants);
    for (name, value) in external_constants {
        let trimmed = value
            .trim_matches(|c: char| c == '"' || c == '\'')
            .to_string();
        env.entry(name.clone())
            .or_insert_with(|| (Some("String".to_string()), Expr::Literal(trimmed)));
    }
    env
}

/// Returns the final env of the file's `<module>` callable, or `None` if the
/// file has none (e.g. Java).
fn evaluate_module(
    file: &models::ir::project::TypedFileRecord,
    global_callables: &IndexedCallables<'_>,
    base_env: &Env,
    file_attrs: Option<&HashMap<String, String>>,
) -> Option<Env> {
    let mangled = mangle_callable_name(MODULE_CALLABLE_NAME, file.language);
    // Check before building the callable map: Java/Go files never carry a module
    // callable. `rev()` matches the last-insert-wins order of the local layer.
    let module_pc = file
        .callables
        .iter()
        .rev()
        .find(|pc| mangle_callable_name(&pc.metadata.name, file.language) == mangled)?
        .clone();

    let mut callables = build_file_local_callables(file, global_callables);
    let evaluator = evaluation_for(file.language);
    let seed_env = build_seed_env(base_env, file_attrs);
    Some(run_statements(
        &mut callables,
        &mangled,
        module_pc,
        evaluator,
        seed_env,
    ))
}

/// Layer per-file attribute defaults on top of the shared base env.
fn build_seed_env(base_env: &Env, file_attrs: Option<&HashMap<String, String>>) -> Env {
    let mut env = base_env.clone();
    if let Some(attrs) = file_attrs {
        for (k, v) in attrs {
            env.entry(k.clone())
                .or_insert_with(|| (Some("String".to_string()), Expr::Literal(v.clone())));
        }
    }
    env
}

/// Evaluate each statement in isolation, which is achieved by having a map with single key-val
/// that is updated for every statement. Successful bindings are continously accumulated.
/// Errors on individual statements are skipped so one unresolvable RHS
/// (e.g. `logger = unknown_fn()`) does not discard earlier results.
/// TODO: Create a better solution to handle errors in symbolic analysis,
/// so symbolic evaluation can evaluate statements on module-level together without halting on error
fn run_statements(
    callables: &mut LayeredCallables<'_>,
    mangled: &str,
    module_pc: ParsedCallable,
    evaluator: &dyn crate::pipeline::pass3::language_backend::LanguageSpecificEvaluator,
    mut env: Env,
) -> Env {
    for stmt in module_pc.ast.statements {
        callables.insert(
            mangled.to_string(),
            ParsedCallable {
                metadata: module_pc.metadata.clone(),
                ast: CallableAst {
                    statements: vec![stmt],
                    nested: vec![],
                },
            },
        );
        if let Ok(analysis) =
            symbolic_evaluation_with_env(&*callables, mangled, evaluator.matcher(), &env)
        {
            env = analysis.final_env;
        }
    }
    env
}

/// Diff the non-empty `Expr::Literal` values of `final_env` against those of
/// the file's seed env.
fn literal_delta(
    final_env: &Env,
    base_env: &Env,
    file_attrs: Option<&HashMap<String, String>>,
) -> ModuleConstsDelta {
    let mut delta = ModuleConstsDelta::default();
    for (name, (_, expr)) in final_env {
        let value = match expr {
            Expr::Literal(value) if !value.is_empty() => Some(value.as_str()),
            _ => None,
        };
        if value == seed_literal(base_env, file_attrs, name) {
            continue;
        }
        match value {
            Some(value) => {
                delta.changed.insert(name.clone(), value.to_string());
            }
            None => {
                delta.removed.insert(name.clone());
            }
        }
    }
    // The evaluator only adds bindings, but stay exact if one is ever dropped.
    let seed_names = base_env
        .keys()
        .chain(file_attrs.into_iter().flat_map(|attrs| attrs.keys()));
    for name in seed_names {
        if !final_env.contains_key(name) && seed_literal(base_env, file_attrs, name).is_some() {
            delta.removed.insert(name.clone());
        }
    }
    delta
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(value: &str) -> (Option<String>, Expr) {
        (Some("String".to_string()), Expr::Literal(value.to_string()))
    }

    /// The old representation: every non-empty literal in the final env.
    fn full_literals(env: &Env) -> HashMap<String, String> {
        env.iter()
            .filter_map(|(name, (_, expr))| match expr {
                Expr::Literal(value) if !value.is_empty() => Some((name.clone(), value.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn delta_lookup_matches_full_literal_set() {
        let base_env: Env = [
            ("KEPT".to_string(), lit("base")),
            ("OVERWRITTEN".to_string(), lit("old")),
            ("DROPPED".to_string(), lit("gone")),
            ("EMPTY".to_string(), lit("")),
            ("NON_LITERAL".to_string(), (None, Expr::Empty)),
        ]
        .into_iter()
        .collect();
        let attrs: PerFileAttrMap = [(
            "f.py".to_string(),
            [
                ("settings.url".to_string(), "http://attr".to_string()),
                // Shadowed by the base env, as in `build_seed_env`.
                ("KEPT".to_string(), "attr".to_string()),
                ("NON_LITERAL".to_string(), "attr".to_string()),
            ]
            .into_iter()
            .collect(),
        )]
        .into_iter()
        .collect();

        let mut final_env = build_seed_env(&base_env, attrs.get("f.py"));
        final_env.insert("OVERWRITTEN".to_string(), lit("new"));
        final_env.insert("DROPPED".to_string(), (None, Expr::Empty));
        final_env.insert("ADDED".to_string(), lit("added"));

        let delta = literal_delta(&final_env, &base_env, attrs.get("f.py"));
        assert_eq!(delta.changed.len(), 2, "only ADDED and OVERWRITTEN differ");
        let consts = PerFileModuleConsts {
            base_env,
            files: [("f.py".to_string(), delta)].into_iter().collect(),
        };

        let expected = full_literals(&final_env);
        let names = [
            "KEPT",
            "OVERWRITTEN",
            "DROPPED",
            "EMPTY",
            "NON_LITERAL",
            "ADDED",
            "settings.url",
            "MISSING",
        ];
        for name in names {
            assert_eq!(
                consts.get("f.py", name, &attrs),
                expected.get(name).map(String::as_str),
                "{name}"
            );
        }
        assert_eq!(consts.get("other.py", "KEPT", &attrs), None);
    }
}
