//! The HTTP method of a call that gets it from a value. The methods and URLs of one way through
//! the code belong together, so both are evaluated at once; where that can't tell which belong
//! together, the method is unknown.

use models::{
    HttpMethod, RestCall,
    ir::{ast::Expr, origins::Element, project::TypedFileRecord},
};
use statix::symbolic::leaves;

use crate::pipeline::pass3::{
    callables::FileEvaluation, environment::file_env::Env, restcalls::Evaluated,
    values::evaluations::Evaluations,
};

/// The binding that tells the results for two unknown methods apart. No source name is like it.
pub(super) const UNKNOWN_METHOD: &str = "$method";

/// The argument that gives the method of one call.
pub(super) struct MethodArgument<'a> {
    value: Expr,
    /// That of the file, with the helpers that the argument calls.
    pub evaluation: FileEvaluation<'a>,
}

impl<'a> MethodArgument<'a> {
    /// `source`: the argument of `call` in `file`. `sure`: gives only values that are sure.
    pub fn new(
        source: &str,
        call: &RestCall,
        file: &TypedFileRecord,
        sure: &Evaluations<'a>,
    ) -> Option<Self> {
        let mut evaluation = FileEvaluation::clone(&*sure.open(file)?);
        let evaluator = evaluation.evaluator;
        let function = (call.function_name.as_str(), call.function_hash.as_str());
        let value = match evaluator.bound_call(source, function, file, sure.files) {
            Some((value, helpers)) => {
                evaluation.add_helpers(helpers);
                value
            }
            None => evaluator.parsed(source).unwrap_or_default(),
        };
        Some(Self { value, evaluation })
    }

    /// `calls`, the results for the URL `template` where the names have the values `names`, with
    /// each method that they can have there. `is_passed`: a caller or the object gave some of the
    /// values, which can decide on the way through the function.
    pub fn with_methods(
        &self,
        calls: Vec<Evaluated>,
        (template, names): (&str, &Env),
        is_passed: bool,
    ) -> Vec<Evaluated> {
        let value = self.evaluation.value(&self.value, names);
        let values = leaves(&value);
        let is_known = values.iter().all(|value| matches!(value, Expr::Literal(_)));
        let is_free = !is_passed && calls.len() == 1 && !reads_choice(template, names);
        let is_sure = values.len() == 1 || is_known && is_free;
        let calls = calls.iter().flat_map(|(call, bindings)| {
            values.iter().map(move |value| {
                let (mut call, mut bindings) = (call.clone(), bindings.clone());
                call.http_method = match value {
                    Expr::Literal(text) if is_sure => text.parse().unwrap_or(HttpMethod::Unknown),
                    _ => HttpMethod::Unknown,
                };
                if call.http_method == HttpMethod::Unknown {
                    bindings.insert(UNKNOWN_METHOD.to_string(), format!("{value:?}"));
                }
                (call, bindings)
            })
        });
        calls.collect()
    }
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
