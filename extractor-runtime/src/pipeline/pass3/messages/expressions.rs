//! Destinations that are expressions, or constants declared as one.

use models::{
    DestinationField, MessageEdge,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{bindings::count_bindings, strings::unquote};

use crate::pipeline::pass3::{
    callables::FileEvaluation,
    captured::is_captured,
    environment::{file_env::Env, pass_module::MODULE_CALLABLE_NAME},
    language_backend::evaluation_for,
    messages::{
        destination_fields::fields_of,
        edges::env_lookup_in,
        files::MessageFiles,
        open_keys::{has_made_key, has_open_part},
    },
    values::definitions::{MAX_STEPS, declaration, definition, is_local},
};

/// Is `source`, a destination of `edge`, made of other values?
pub(super) fn is_composed(source: &str, edge: &MessageEdge, file: &TypedFileRecord) -> bool {
    let function = (edge.function_name.as_str(), edge.function_hash.as_str());
    evaluation_for(file.language).is_some_and(|e| e.is_composed(source, function, file))
}

/// The names in `source`: `a.b + c` -> `a.b`, `c`.
fn names_in(source: &str) -> impl Iterator<Item = &str> {
    let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    let names = source.split(move |c| !in_name(c));
    names.filter(|name| name.starts_with(|c: char| c.is_alphabetic() || c == '_'))
}

/// Does the code of the module bind `name` exactly once, also as in `host, name = load()`?
pub(super) fn is_bound_once(name: &str, file: &TypedFileRecord) -> bool {
    let mut callables = file.callables.iter();
    let module = callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME);
    module.is_some_and(|module| count_bindings(&module.ast.statements, name) == 1)
}

impl MessageFiles<'_, '_> {
    /// The expression that the constant `name` of `file` is declared as, and the file that does.
    fn declared_expression<'f>(
        &'f self,
        name: &str,
        file: &'f TypedFileRecord,
    ) -> Option<(&'f str, &'f TypedFileRecord)> {
        let evaluator = evaluation_for(file.language)?;
        let (constant, source) = declaration(name, file, self.project_ir, MAX_STEPS)?;
        let value = constant.value.trim();
        let is_sure = is_bound_once(&constant.variable_name, source);
        (is_sure && evaluator.is_composed(value, ("", ""), source)).then_some((value, source))
    }

    /// Is a destination of `edge` a constant that is declared as an expression?
    pub fn reads_expressions(&self, edge: &MessageEdge, file: &TypedFileRecord) -> bool {
        fields_of(edge).any(|field| {
            !is_local(field, edge, file) && self.declared_expression(field, file).is_some()
        })
    }

    /// `source`, an expression in `function` of `file`, for `evaluation`.
    pub fn bind(
        &self,
        source: &str,
        function: (&str, &str),
        file: &TypedFileRecord,
        evaluation: &mut FileEvaluation<'_>,
    ) -> Option<Expr> {
        let (evaluator, files) = (evaluation.evaluator, &self.project_ir.files);
        let (value, helpers) = evaluator.bound_destination(source, function, file, files)?;
        evaluation.add_helpers(helpers);
        Some(value)
    }

    /// The constants that the destinations of `edge` name and that are declared as an expression,
    /// with their values. Those that are only known as source text are unknown.
    pub fn constants(
        &self,
        edge: &MessageEdge,
        (file, env): (&TypedFileRecord, &Env),
        evaluation: &mut FileEvaluation<'_>,
    ) -> Vec<(String, Expr)> {
        let is_made = has_made_key(edge);
        let has_parts = is_made || fields_of(edge).any(|field| is_composed(field, edge, file));
        let names = fields_of(edge).flat_map(names_in);
        let names: Vec<&str> = names
            .filter(|name| {
                !is_local(name, edge, file)
                    && !is_composed(name, edge, file)
                    && !is_captured(name, &edge.function_hash, &file.callables)
            })
            .collect();
        let constants = names.into_iter().filter_map(|name| {
            let is_given = self.evaluations.given.contains_key(name);
            let declared = self.declared_expression(name, file);
            if let Some(declared) = declared.filter(|_| !is_given) {
                let value = self.constant_value(declared, evaluation);
                return Some((name.to_string(), value.unwrap_or_default()));
            }
            if is_made && let Some(value) = self.resolver.values.eval_own(name, file) {
                return Some((name.to_string(), Expr::Literal(value)));
            }
            // A name alone keeps its text.
            (has_parts && self.is_source(name, env, file)).then(|| (name.to_string(), Expr::Empty))
        });
        constants.collect()
    }

    /// The value of the constant that `file` declares as `source`, in the environment of the code
    /// that reads it, whose `evaluation` this is.
    fn constant_value(
        &self,
        (source, file): (&str, &TypedFileRecord),
        evaluation: &mut FileEvaluation<'_>,
    ) -> Option<Expr> {
        let expression = self.bind(source, ("", ""), file, evaluation)?;
        let mut names = self.evaluations.open(file)?.env.clone();
        for name in names_in(source) {
            if self.is_source(name, &names, file) {
                names.remove(name);
            }
        }
        Some(evaluation.value(&expression, &names))
    }

    /// Does `env` have only the source text of what `name` is declared as?
    fn is_source(&self, name: &str, env: &Env, file: &TypedFileRecord) -> bool {
        let value = env.get(name);
        value.is_some_and(
            |(_, value)| matches!(value, Expr::Literal(text) if !self.is_value(name, text, file)),
        )
    }

    /// Is `text`, that of `name` in `file`, no source text?
    pub fn is_value(&self, name: &str, text: &str, file: &TypedFileRecord) -> bool {
        let sources = &self.resolver.sources;
        env_lookup_in(text, file).is_none() && !sources.contain(name, text, file, self.project_ir)
    }

    /// Marks the expressions in `edge` that are still there as unknown, unless one name gives
    /// their value: a name or literal in them is not the destination.
    pub fn close(&self, edge: &mut MessageEdge, (file, env): (&TypedFileRecord, &Env)) {
        for field in DestinationField::ALL {
            let Some(raw) = edge.field(field).map(str::trim) else {
                continue;
            };
            let is_hidden = self.is_hidden(raw, edge, (file, env));
            if is_hidden || is_composed(raw, edge, file) {
                let source = self.known_source(raw, edge, (file, env));
                let closed = source.unwrap_or_else(|| format!("{{{raw}}}"));
                *edge.field_mut(field) = Some(closed);
            }
        }
    }

    /// Is `name` a variable of the function of `edge` or of one around it, without a known value?
    /// The module can have another one, or a consumer a topic that is only called like it. One that
    /// gets the value of a constant with a similar name is not hidden.
    fn is_hidden(
        &self,
        name: &str,
        edge: &MessageEdge,
        (file, env): (&TypedFileRecord, &Env),
    ) -> bool {
        let is_own = || {
            is_local(name, edge, file) || is_captured(name, &edge.function_hash, &file.callables)
        };
        let is_word = || name.chars().all(|c| c.is_alphanumeric() || c == '_');
        let hides = || evaluation_for(file.language).is_some_and(|e| e.hides_unknown_names());
        let has_no_guess = || {
            let found = self.resolver.resolve(name, file, env);
            found.unknown.is_some() && found.text == name
        };
        let is_unknown = || env.contains_key(name) || is_word() && hides() && has_no_guess();
        unquote(name).is_none() && is_own() && is_unknown()
    }

    /// The last value of `raw`, as in `x or NAME`, if it has a value or a declaration.
    fn known_source(
        &self,
        raw: &str,
        edge: &MessageEdge,
        (file, env): (&TypedFileRecord, &Env),
    ) -> Option<String> {
        let source = evaluation_for(file.language)?.last_source(raw)?;
        let root = source.split('.').next().unwrap_or_default();
        if self.is_hidden(root, edge, (file, env)) {
            return None;
        }
        let resolved = self.resolver.resolve(&source, file, env);
        let is_known = resolved.guess
            || resolved
                .unknown
                .is_none_or(|name| definition(&name, edge, file, self.project_ir).is_some());
        (is_known && !is_composed(&source, edge, file)).then_some(source)
    }
}

/// `edge` after `raw`, whose exchange is an expression, got its values: without an exchange the
/// routing key names the queue.
pub(super) fn to_default_exchange(
    edge: &mut MessageEdge,
    raw: &MessageEdge,
    file: &TypedFileRecord,
) {
    let was_expression = raw.exchange.as_deref();
    let was_expression = was_expression.is_some_and(|exchange| is_composed(exchange, raw, file));
    let is_default = edge.exchange.as_deref().and_then(unquote) == Some("");
    if was_expression && is_default && edge.queue.is_none() {
        edge.exchange = None;
        if has_open_part(edge) {
            // A queue has no patterns.
            edge.routing_key = raw.routing_key.clone();
        }
        edge.queue = edge.routing_key.clone();
    }
}
