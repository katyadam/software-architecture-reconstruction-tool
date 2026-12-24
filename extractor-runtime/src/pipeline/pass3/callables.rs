use std::collections::HashMap;

use models::{
    ParsedCallable,
    ir::{ast::Expr, language::Language, project::TypedFileRecord},
};
use statix::{
    call_site::CallSite,
    callables::{CallableLookup, IndexedCallables, LayeredCallables},
    error::EvalError,
    symbolic::AnalysisResult,
    symbolic_evaluation_at,
};

use crate::pipeline::{
    pass2::callables::mangle_callable_name,
    pass3::{
        env::Env,
        language_backend::{LanguageSpecificEvaluator, evaluation_for},
    },
};

/// Build a per-file callable map where local definitions override globals.
///
/// Each callable is inserted twice: once under its mangled type-signature key (used
/// for cross-call resolution) and once under its unique hash (used for direct
/// restcall evaluation to avoid collisions between anonymous functions with identical
/// signatures, e.g. multiple `_` route handlers in the same file).
///
/// The global map is borrowed, not cloned: only the file's own callables are copied
/// into the local layer, so the cost is proportional to the file, not the project.
/// Build `global_callables` once per pass, since it holds the name index.
pub(crate) fn build_file_local_callables<'a>(
    file: &TypedFileRecord,
    global_callables: &'a IndexedCallables<'a>,
) -> LayeredCallables<'a> {
    let mut map = LayeredCallables::new(global_callables);
    for pc in &file.callables {
        let mangled = mangle_callable_name(&pc.metadata.name, file.language);
        map.insert(mangled, pc.clone());
        if !pc.metadata.hash.is_empty() {
            map.insert(pc.metadata.hash.clone(), pc.clone());
        }
    }
    map
}

/// Merge enum variant maps across all files; first definition wins on name collisions.
pub(crate) fn build_merged_enums(files: &[TypedFileRecord]) -> HashMap<String, Vec<String>> {
    let mut enums = HashMap::new();
    for file in files {
        for e in &file.enums {
            enums
                .entry(e.name.clone())
                .or_insert_with(|| e.variants.clone());
        }
    }
    enums
}

/// Evaluates the functions of one file.
pub(super) struct FileEvaluation<'a> {
    callables: LayeredCallables<'a>,
    pub evaluator: &'static dyn LanguageSpecificEvaluator,
    language: Language,
    pub env: Env,
    /// By hash of the nested function: the outer variables it reads.
    captured: HashMap<String, Env>,
    /// Only values that are sure, see `AnalysisContext::exact`.
    exact: bool,
}

impl<'a> FileEvaluation<'a> {
    pub fn new(
        file: &TypedFileRecord,
        global_callables: &'a IndexedCallables<'a>,
        env: Env,
        exact: bool,
        files: &[TypedFileRecord],
    ) -> Option<Self> {
        let mut evaluation = Self {
            callables: build_file_local_callables(file, global_callables),
            evaluator: evaluation_for(file.language)?,
            language: file.language,
            env,
            captured: HashMap::new(),
            exact,
        };
        // Exact values come from no call.
        if !exact {
            for (key, method) in evaluation.evaluator.bound_helpers(file, files) {
                evaluation.callables.insert(key, method);
            }
        }
        evaluation.captured = evaluation.captured_scopes(&file.callables);
        Some(evaluation)
    }

    /// Adds `variant`, the function with this hash but other defaults. Returns its key, which
    /// `at_call` takes as a hash.
    pub fn add_variant(&mut self, function_hash: &str, variant: ParsedCallable) -> String {
        let key = format!("{function_hash}#called");
        if let Some(captured) = self.captured.get(function_hash).cloned() {
            self.captured.insert(key.clone(), captured);
        }
        self.callables.insert(key.clone(), variant);
        key
    }

    /// The function with the values its variables have `offset` bytes after its start; at its
    /// end if that is not known. `operands`: see [`symbolic_evaluation_at`].
    pub fn at_call(
        &self,
        function_name: &str,
        function_hash: &str,
        offset: Option<u32>,
        operands: &[(String, Expr)],
    ) -> Result<AnalysisResult, EvalError> {
        let mut env = self.env.clone();
        for (name, value) in self.captured.get(function_hash).into_iter().flatten() {
            env.entry(name.clone()).or_insert_with(|| value.clone());
        }
        let site = offset.map(|offset| CallSite {
            offset,
            runs_later: false,
        });
        self.evaluate(function_name, function_hash, &env, site, operands)
    }

    /// The hash names exactly one function text; functions with equal headers share the name,
    /// so that a position says nothing there.
    fn evaluate(
        &self,
        function_name: &str,
        function_hash: &str,
        env: &Env,
        site: Option<CallSite>,
        operands: &[(String, Expr)],
    ) -> Result<AnalysisResult, EvalError> {
        let by_hash = !function_hash.is_empty() && self.callables.contains_key(function_hash);
        let key = match by_hash {
            true => function_hash.to_string(),
            false => mangle_callable_name(function_name, self.language),
        };
        let site = site.filter(|_| by_hash);
        symbolic_evaluation_at(
            &self.callables,
            &key,
            self.evaluator.matcher(),
            env,
            site,
            operands,
            self.exact,
        )
    }

    /// A nested function runs at an unknown time after its definition: its outer variables have
    /// every value from then on.
    fn captured_scopes(&self, callables: &[ParsedCallable]) -> HashMap<String, Env> {
        let mut scopes: HashMap<String, Env> = HashMap::new();
        for ParsedCallable { metadata, ast } in callables {
            for nested in &ast.nested {
                let site = CallSite {
                    offset: nested.start.saturating_sub(ast.start),
                    runs_later: true,
                };
                let Ok(result) =
                    self.evaluate(&metadata.name, &metadata.hash, &self.env, Some(site), &[])
                else {
                    continue;
                };
                let captured: Env = nested
                    .captured
                    .iter()
                    .filter_map(|var| Some((var.clone(), result.final_env.get(var)?.clone())))
                    .filter(|(_, (_, expr))| *expr != Expr::Empty)
                    .collect();
                if !captured.is_empty() {
                    scopes.entry(nested.hash.clone()).or_insert(captured);
                }
            }
        }
        scopes
    }
}
