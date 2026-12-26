//! The HTTP method of a call that gets it from a value. The methods and URLs of one way through
//! the code belong together, so both are evaluated at once. Where that can't tell which belong
//! together, or a method is not known, the language decides: it keeps such calls, or drops them.

use std::{collections::HashMap, rc::Rc};

use models::{
    HttpMethod, RestCall,
    interaction_kind::host_of,
    ir::{ast::Expr, origins::Element, project::TypedFileRecord},
};
use statix::{
    or_value::IF_CALL,
    symbolic::{is_none, leaves},
};

use crate::pipeline::pass3::{
    callables::FileEvaluation, environment::file_env::Env, restcalls::Evaluated,
    values::evaluations::Evaluations,
};

/// The binding with the value of an unknown method, in braces if it is no text: it tells the results
/// for two of them apart. No source name is like it.
pub(super) const UNKNOWN_METHOD: &str = "$method";

/// The argument that gives the method of one call.
pub(super) struct MethodArgument<'a> {
    pub source: String,
    value: Expr,
    /// That of the file, with the helpers that the argument calls.
    pub evaluation: Rc<FileEvaluation<'a>>,
    /// Does the call stay with an unknown method, where its host is known?
    keeps_unknown: bool,
}

impl<'a> MethodArgument<'a> {
    /// `source`: that of the argument of `call` in `file`.
    pub fn new(
        (source, keeps_unknown): (&str, bool),
        call: &RestCall,
        file: &TypedFileRecord,
        evaluations: &Evaluations<'a>,
    ) -> Option<Self> {
        let mut evaluation = evaluations.open(file)?;
        let evaluator = evaluation.evaluator;
        let function = (call.function_name.as_str(), call.function_hash.as_str());
        let value = match evaluator.bound_call(source, function, file, evaluations.files) {
            Some((value, helpers)) => {
                Rc::make_mut(&mut evaluation).add_helpers(helpers);
                value
            }
            None => evaluator.parsed(source).unwrap_or_default(),
        };
        Some(Self {
            source: source.to_string(),
            value,
            evaluation,
            keeps_unknown,
        })
    }

    /// `calls`, the results for the URL `template` where the names have the values `names`, with
    /// each method that they can have there. `is_passed`: a caller or the object gave some of the
    /// values, which can decide on the way through the function.
    pub fn with_methods(
        &self,
        calls: Vec<Evaluated>,
        (template, names): (&str, &Env),
        is_passed: bool,
        enums: &HashMap<String, Vec<String>>,
    ) -> Vec<Evaluated> {
        let values = self.values(names, enums);
        let is_known = values.iter().all(|value| matches!(value, Expr::Literal(_)));
        let is_free = !is_passed && calls.len() == 1 && !reads_choice(template, names);
        // A language that keeps unknown methods has each with each URL instead.
        let is_sure = self.keeps_unknown || values.len() == 1 || is_known && is_free;
        let calls = calls.iter().flat_map(|(call, bindings)| {
            values.iter().map(move |value| {
                let (mut call, mut bindings) = (call.clone(), bindings.clone());
                call.http_method = match value {
                    Expr::Literal(text) if is_sure => text.parse().unwrap_or(HttpMethod::Unknown),
                    _ => HttpMethod::Unknown,
                };
                if call.http_method == HttpMethod::Unknown {
                    let text = match value {
                        Expr::Literal(text) => text.clone(),
                        value => format!("{{{value:?}}}"),
                    };
                    bindings.insert(UNKNOWN_METHOD.to_string(), text);
                }
                (call, bindings)
            })
        });
        calls.collect()
    }

    /// The values of the argument, only sure ones. Where unknown methods stay, the texts of a variable
    /// count alone, like those of a URL; one with a hole is unknown.
    fn values(&self, names: &Env, enums: &HashMap<String, Vec<String>>) -> Vec<Expr> {
        let mut values = self.values_of(&self.value, names);
        if !self.keeps_unknown {
            return values;
        }
        if let [Expr::Var(name)] = &values[..]
            && let Some((Some(datatype), _)) = names.get(name)
            && let Some(variants) = enums.get(datatype)
        {
            return variants.iter().cloned().map(Expr::Literal).collect();
        }
        for value in &mut values {
            if let Some(method) = member(value) {
                *value = Expr::Literal(method.as_str().to_string());
            }
        }
        let is_name = matches!(self.value, Expr::Var(_) | Expr::Attr { .. });
        let is_known = values.iter().all(is_text);
        let is_literal = |value: &Expr| matches!(value, Expr::Literal(_)) && !is_none(value);
        values.retain(|value| is_literal(value) && (is_name || is_known));
        for hole in values.iter_mut().filter(|value| !is_text(value)) {
            *hole = Expr::Empty;
        }
        if values.is_empty() {
            values.push(Expr::Empty);
        }
        values
    }

    /// The values of `expr`, or itself if nothing is known of it: it can name a member of a type.
    fn values_of(&self, expr: &Expr, names: &Env) -> Vec<Expr> {
        if let Expr::Call { name, args, .. } = expr
            && name == IF_CALL
        {
            return (args.iter().flat_map(|side| self.values_of(side, names))).collect();
        }
        let value = self.evaluation.sure_value(expr, names);
        let value = if value == Expr::Empty { expr } else { &value };
        leaves(value).into_iter().cloned().collect()
    }

    /// `call` as it counts if unknown methods stay: `None` with a known text that is no method, or
    /// without a known host beside an unknown one, as many functions that send no HTTP request have
    /// the same name. Else `known_calls` decides on it.
    pub fn settled(&self, (call, mut bindings): Evaluated) -> Option<Evaluated> {
        if !self.keeps_unknown {
            return Some((call, bindings));
        }
        let text = bindings.remove(UNKNOWN_METHOD);
        let is_open = text.is_none_or(|text| text.starts_with('{') && text.ends_with('}'));
        let is_known = call.http_method != HttpMethod::Unknown;
        (is_open && (is_known || has_known_host(&call.target_uri))).then_some((call, bindings))
    }
}

/// The method that `value` names as a member of a type: `HTTPMethod.GET`.
fn member(value: &Expr) -> Option<HttpMethod> {
    let name = match value {
        Expr::Literal(text) => text.rsplit_once('.')?.1,
        Expr::Attr { field, .. } => field,
        _ => return None,
    };
    let mut all = HttpMethod::ALL.into_iter();
    all.find(|method| method.as_str() == name)
}

/// A known text, not `None` or the source of an expression.
fn is_text(value: &Expr) -> bool {
    matches!(value, Expr::Literal(text) if !text.contains(['{', '}', '('])) && !is_none(value)
}

/// Quotes of the source can be left in a URL. Beside a variable, a host has one or a brace.
fn has_known_host(uri: &str) -> bool {
    const QUOTES: [char; 2] = ['"', '\''];
    let uri = uri.trim_start_matches(QUOTES);
    let host = host_of(uri).trim_end_matches(QUOTES);
    uri.starts_with("http") && !host.is_empty() && !host.contains(['{', '}', '"', '\''])
}

/// Does `source` read a name that has one of several values?
pub(super) fn reads_choice(source: &str, names: &Env) -> bool {
    fn is_choice(value: &Expr) -> bool {
        match value {
            Expr::Joined { .. } => {
                leaves(value).len() > 1 || leaves(value).into_iter().any(is_choice)
            }
            Expr::Concat(left, right) => is_choice(left) || is_choice(right),
            _ => false,
        }
    }
    let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '$');
    // Without what is in quotes.
    let code = source.split('"').step_by(2);
    let mut read = code.flat_map(|c| c.split(|c| !in_name(c))).chain([source]);
    read.any(|name| names.get(name).is_some_and(|(_, value)| is_choice(value)))
}

/// The names in `env` but for texts that are a method: a constant found by its name alone can be
/// that of an unrelated class.
pub(super) fn without_methods(mut env: Env) -> Env {
    let is_method =
        |value: &Expr| matches!(value, Expr::Literal(text) if text.parse::<HttpMethod>().is_ok());
    env.retain(|_, (_, value)| !is_method(value));
    env
}

/// The results of a call with the methods that `by_value`, its evaluation with them, found.
/// `mentioned`: the method in the source of an argument, which counts if the value is not known.
/// `with`: the results with this method for all URLs; those of `by_value` have only sure URLs.
pub(super) fn known_calls(
    mut by_value: Element<Evaluated>,
    mentioned: Option<HttpMethod>,
    mut with: impl FnMut(HttpMethod) -> Element<Evaluated>,
) -> Element<Evaluated> {
    let is_unknown = |(call, _): &Evaluated| call.http_method == HttpMethod::Unknown;
    let results = calls_of(&by_value);
    let is_open = results.is_empty() || results.iter().any(|result| is_unknown(result));
    let first = results.first().map(|(call, _)| call.http_method);
    if let Some(only) = first.filter(|_| !is_open)
        && results.iter().all(|(call, _)| call.http_method == only)
    {
        return with(only);
    }
    if let Some(mut mentioned) = mentioned.map(with) {
        // Per URL: its known methods, unless one of them is not known.
        let is_sure = |(call, _): &Evaluated| {
            let mut at = (results.iter()).filter(|(known, _)| known.target_uri == call.target_uri);
            at.clone().next().is_some() && !at.any(|result| is_unknown(result))
        };
        if calls_of(&mentioned).into_iter().all(is_sure) && !is_open {
            return by_value;
        }
        if mentioned.passed.is_empty() == by_value.passed.is_empty() {
            for (all, known) in [
                (&mut mentioned.passed, &by_value.passed),
                (&mut mentioned.found, &by_value.found),
            ] {
                all.retain(|(call, _)| !is_sure(call));
                all.extend(known.iter().filter(|(call, _)| is_sure(call)).cloned());
            }
        }
        return mentioned;
    }
    let had_passed = !by_value.passed.is_empty();
    by_value.passed.retain(|(result, _)| !is_unknown(result));
    by_value.found.retain(|(result, _)| !is_unknown(result));
    // Without the callers these would count.
    if had_passed && by_value.passed.is_empty() {
        by_value.found.clear();
    }
    by_value
}

/// The results that count: those with the values of callers, if there are any.
fn calls_of(element: &Element<Evaluated>) -> Vec<&Evaluated> {
    let counted = match element.passed.is_empty() {
        true => &element.found,
        false => &element.passed,
    };
    counted.iter().map(|(call, _)| call).collect()
}
