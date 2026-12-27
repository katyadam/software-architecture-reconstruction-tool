use std::collections::HashMap;

use models::{
    ParsedCallable,
    ir::{ast::Expr, language::Language, project::TypedFileRecord},
};
use statix::{
    call_site::CallSite,
    callables::{CallableLookup, IndexedCallables, LayeredCallables},
    error::EvalError,
    objects::Object,
    symbolic::{AnalysisContext, AnalysisResult, SymbolicEvaluator},
};

use crate::pipeline::{
    pass2::callables::mangle_callable_name,
    pass3::{
        captured::functions_around,
        environment::{
            file_env::Env, pass_module::MODULE_CALLABLE_NAME, settings_fields::is_replaced,
        },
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
#[derive(Clone)]
pub(super) struct FileEvaluation<'a> {
    callables: LayeredCallables<'a>,
    pub evaluator: &'static dyn LanguageSpecificEvaluator,
    language: Language,
    pub env: Env,
    /// The constants that the user gives.
    given: &'a HashMap<String, String>,
    /// The functions of the file.
    own: Vec<ParsedCallable>,
    /// By hash of the nested function: the variables of the functions around it, empty if unknown.
    captured: HashMap<String, Env>,
    /// Only values that are sure, see `AnalysisContext::exact`.
    pub exact: bool,
}

impl<'a> FileEvaluation<'a> {
    pub fn new(
        file: &TypedFileRecord,
        global_callables: &'a IndexedCallables<'a>,
        (env, given): (Env, &'a HashMap<String, String>),
        exact: bool,
        files: &[TypedFileRecord],
    ) -> Option<Self> {
        let mut evaluation = Self {
            callables: build_file_local_callables(file, global_callables),
            evaluator: evaluation_for(file.language)?,
            language: file.language,
            env,
            given,
            own: file.callables.clone(),
            captured: HashMap::new(),
            exact,
        };
        evaluation.add_helpers(evaluation.evaluator.bound_helpers(file, files, exact));
        let nested = file.callables.iter().flat_map(|c| &c.ast.nested);
        let captured = nested.map(|n| {
            let names = evaluation.captured_by(&n.hash, &evaluation.env, None);
            (n.hash.clone(), names)
        });
        evaluation.captured = captured.collect();
        Some(evaluation)
    }

    /// Adds methods by the key that bound calls name them with.
    pub fn add_helpers(&mut self, helpers: Vec<(String, ParsedCallable)>) {
        for (key, method) in helpers {
            self.callables.insert(key, method);
        }
    }

    /// The function with the values its variables have `offset` bytes after its start; at its
    /// end if that is not known. `operands`: expressions there with their source, which is the
    /// name of their value if a method they call gives a text. `object`: what the function sees
    /// of the object that it runs on. `variant`: the function, or one around it, with other
    /// defaults.
    pub fn at_call(
        &self,
        (function_name, function_hash): (&str, &str),
        variant: Option<&ParsedCallable>,
        offset: Option<u32>,
        operands: &[(String, Expr)],
        object: &Object,
    ) -> Result<AnalysisResult, EvalError> {
        let env = self.names_in(function_hash, object, variant);
        let variant = variant.filter(|v| v.metadata.hash == function_hash);
        let site = offset.map(at);
        // An argument of the constructor counts instead of the parameter.
        let key = self.key(function_name, function_hash);
        let own = variant.or_else(|| self.callables.get(&key));
        let own = own.filter(|f| {
            let mut parameters = f.metadata.parameters.iter();
            variant.is_some() || parameters.any(|p| object.contains_key(&p.name))
        });
        if let Some(mut function) = own.cloned() {
            let parameters = &mut function.metadata.parameters;
            parameters.retain(|p| !object.contains_key(&p.name));
            let context = self.context(&env);
            return SymbolicEvaluator::eval_function(
                &key, &function, &context, &env, site, operands,
            );
        }
        self.evaluate(function_name, function_hash, &env, site, operands)
    }

    /// The names that the function starts with, but for its parameters. `variant`: see `at_call`.
    pub fn names_in(
        &self,
        function_hash: &str,
        object: &Object,
        variant: Option<&ParsedCallable>,
    ) -> Env {
        let mut env = self.env.clone();
        for (name, values) in object {
            let literal = |text: &String| Expr::Literal(text.clone());
            let value = match &values[..] {
                [text] => literal(text),
                texts => Expr::Joined {
                    vals: texts.iter().map(literal).collect(),
                },
            };
            let value = (Some("String".to_string()), value);
            // A constant that the user gives for an attribute counts more, and so does the
            // deployment of the service that uses shared settings.
            let is_given = self.given.contains_key(name) || is_replaced(&self.env, name, values);
            if !name.contains('.') || !is_given {
                env.insert(name.clone(), value);
            }
        }
        let is_around = variant.is_some_and(|v| v.metadata.hash != function_hash);
        let found = (is_around || !object.is_empty())
            .then(|| self.captured_by(function_hash, &env, variant));
        let captured = found.as_ref().or_else(|| self.captured.get(function_hash));
        for (name, value) in captured.into_iter().flatten() {
            if !object.contains_key(name) {
                capture(&mut env, name, value);
            }
        }
        env
    }

    fn context<'c>(&'c self, env: &'c Env) -> AnalysisContext<'c> {
        let mut context = AnalysisContext::new(&self.callables, self.evaluator.matcher().into());
        context.deployed = Some(env);
        context.exact = self.exact;
        context.env_defaults = true;
        context
    }

    fn key(&self, function_name: &str, function_hash: &str) -> String {
        match self.has(function_hash) {
            true => function_hash.to_string(),
            false => mangle_callable_name(function_name, self.language),
        }
    }

    fn has(&self, function_hash: &str) -> bool {
        !function_hash.is_empty() && self.callables.contains_key(function_hash)
    }

    pub fn function(&self, hash: &str) -> Option<ParsedCallable> {
        self.callables.get(hash).cloned()
    }

    /// See [`statix::objects::Evaluate::names_at`].
    pub fn names_at(&self, function: &ParsedCallable, offset: Option<u32>, known: &Env) -> Env {
        let mut function = function.clone();
        let hash = function.metadata.hash.clone();
        let mut env = self.names_in(&hash, &Object::new(), None);
        env.extend(known.clone());
        let parameters = &mut function.metadata.parameters;
        parameters.retain(|p| !known.contains_key(&p.name));
        let mut context = self.context(&env);
        context.tolerant = true;
        let site = offset.map(at);
        let result = SymbolicEvaluator::eval_function(&hash, &function, &context, &env, site, &[]);
        result.map_or_else(|_| Env::new(), |result| result.final_env)
    }

    /// `at_call` for code that it can't evaluate: what the function starts with. A module goes on
    /// where a function fails: only what fails there is unknown.
    pub fn despite_errors(
        &self,
        (hash, offset): (&str, Option<u32>),
        variant: Option<&ParsedCallable>,
        operands: &[(String, Expr)],
        object: &Object,
    ) -> AnalysisResult {
        let env = self.names_in(hash, object, variant);
        let module = self.callables.get(hash);
        let module = module.filter(|f| f.metadata.name == MODULE_CALLABLE_NAME);
        let known = module.and_then(|module| {
            let mut context = self.context(&env);
            context.tolerant = true;
            let site = offset.map(at);
            SymbolicEvaluator::eval_function(hash, module, &context, &env, site, operands).ok()
        });
        known.unwrap_or(AnalysisResult {
            return_value: Expr::Empty,
            final_env: env,
        })
    }

    /// See [`statix::objects::Evaluate::value`].
    pub fn value(&self, expr: &Expr, names: &Env) -> Expr {
        self.value_in(self.context(&self.env), expr, names)
    }

    /// `value`, only a sure one: `a or b` keeps an unknown `a`.
    pub fn sure_value(&self, expr: &Expr, names: &Env) -> Expr {
        let mut context = self.context(&self.env);
        context.exact = true;
        context.keeps_unset = true;
        self.value_in(context, expr, names)
    }

    fn value_in(&self, mut context: AnalysisContext, expr: &Expr, names: &Env) -> Expr {
        // Without a hole it needs no names, and a copy of them costs more than all the rest.
        if matches!(expr, Expr::Literal(text) if !text.contains(['{', '}'])) {
            return expr.clone();
        }
        context.tolerant = true;
        SymbolicEvaluator::eval_expression(expr, &context, names.clone())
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
        let site = site.filter(|_| self.has(function_hash));
        let key = self.key(function_name, function_hash);
        let context = self.context(env);
        SymbolicEvaluator::eval_callable_with_env(&key, &context, env, site, operands)
    }

    /// The variables of the functions around the function `hash`, empty if unknown. It runs at an
    /// unknown time after its definition: they have every value from then on. `env`: the names of
    /// the module. `variant`: one of those functions with other defaults.
    fn captured_by(&self, hash: &str, env: &Env, variant: Option<&ParsedCallable>) -> Env {
        let around: Vec<_> = functions_around(hash, &self.own).collect();
        if around.is_empty() {
            return Env::new();
        }
        let mut names = env.clone();
        let mut captured = Env::new();
        for (outer, nested) in around.into_iter().rev() {
            let site = Some(CallSite {
                offset: nested.start.saturating_sub(outer.ast.start),
                runs_later: true,
            });
            let hash = &outer.metadata.hash;
            let variant = variant.filter(|v| v.metadata.hash == *hash);
            let function = variant
                .or_else(|| self.callables.get(hash))
                .unwrap_or(outer);
            let evaluate = |tolerant| {
                let mut context = self.context(&names);
                context.tolerant = tolerant;
                SymbolicEvaluator::eval_function(hash, function, &context, &names, site, &[])
            };
            // What fails there says nothing about its other variables.
            let result = evaluate(false).or_else(|_| evaluate(true));
            let mut found = result.map_or_else(|_| Env::new(), |result| result.final_env);
            for name in &nested.captured {
                let value = found.remove(name).unwrap_or_default();
                capture(&mut names, name, &value);
                captured.insert(name.clone(), value);
            }
        }
        captured
    }
}

/// Sets a variable from around a nested function. An unknown one still hides that of the module.
fn capture(names: &mut Env, name: &str, value: &(Option<String>, Expr)) {
    if value.1 != Expr::Empty {
        names.insert(name.to_string(), value.clone());
    } else if let Some(hidden) = names.get_mut(name) {
        *hidden = Default::default();
    }
}

fn at(offset: u32) -> CallSite {
    CallSite {
        offset,
        runs_later: false,
    }
}
