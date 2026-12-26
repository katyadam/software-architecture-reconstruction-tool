//! The texts that the arguments of a call can stand for. What is not known of one is a hole:
//! `BASE + "/items/" + id` -> `http://shop/items/{$id}`. The `$` keeps the function that gets it
//! from reading a variable of its own there.

use std::rc::Rc;

use models::{
    ParsedCallStatement, ParsedCallable,
    ir::{ast::Expr, language_rules::CallIn, project::TypedFileRecord},
};
use statix::{
    objects::Object,
    strings::{split_concat, unquote},
    symbolic::{AnalysisResult, has_text},
};

use crate::pipeline::pass3::{
    callables::FileEvaluation, callers::passed_values::PassedValues, http_methods::reads_choice,
};

/// Most combinations of the values of one call.
const MAX_VALUES: usize = 256;

pub(super) struct ArgumentTexts<'a, 's> {
    values: &'s PassedValues<'s, 'a>,
    call: &'a ParsedCallStatement,
    hash: &'s str,
    evaluation: Rc<FileEvaluation<'a>>,
    /// The operands of each argument.
    arguments: Vec<Vec<&'s str>>,
    /// The operands that only the evaluator can read, by their name in the evaluation.
    bound: Vec<(&'s str, (String, Expr))>,
}

impl<'a, 's> ArgumentTexts<'a, 's> {
    /// `sources`: arguments of `call`, in the function `hash` of `file`.
    pub fn new(
        values: &'s PassedValues<'s, 'a>,
        (file, call): CallIn<'a>,
        hash: &'s str,
        sources: &'s [String],
    ) -> Option<Self> {
        let evaluation = values.evaluations.open(file)?;
        let arguments: Vec<_> = sources.iter().map(|source| split_concat(source)).collect();
        let mut texts = Self {
            values,
            call,
            hash,
            evaluation,
            arguments,
            bound: vec![],
        };
        texts.bind_operands(file);
        Some(texts)
    }

    fn bind_operands(&mut self, file: &TypedFileRecord) {
        let files = self.values.evaluations.files;
        let function = (self.function_name(), self.hash);
        let mut helpers = Vec::new();
        for operand in self.arguments.iter().flatten() {
            // The name of a constant can stand for a sure value that only its language knows.
            let is_name = is_name(operand);
            if is_name && !self.evaluation.exact {
                continue;
            }
            let is_call =
                is_name || operand.ends_with(')') && !operand.starts_with(['"', '\'', '(']);
            let evaluator = self.evaluation.evaluator;
            let bound = is_call.then(|| evaluator.bound_call(operand, function, file, files));
            let parsed = || Some((evaluator.parsed(operand)?, vec![]));
            if let Some((call, found)) = bound.flatten().or_else(parsed) {
                let name = format!("${}", self.bound.len());
                self.bound.push((operand, (name, call)));
                helpers.extend(found);
            }
        }
        if !helpers.is_empty() {
            let mut evaluation = FileEvaluation::clone(&self.evaluation);
            evaluation.add_helpers(helpers);
            self.evaluation = Rc::new(evaluation);
        }
    }

    fn function_name(&self) -> &'a str {
        let name = &self.call.metadata.enclosing_function_name;
        name.as_deref().unwrap_or_default()
    }

    /// The values of all arguments, once for each combination. `object`: what the function of the
    /// call sees of the object that it runs on.
    /// `variant`: that function, or one around it, with other defaults.
    pub fn values(&self, object: &Object, variant: Option<&ParsedCallable>) -> Vec<Vec<String>> {
        let calls = self.bound.iter().map(|(_, call)| call.clone());
        let function = (self.function_name(), self.hash);
        let offset = Some(self.call.offset());
        let calls: Vec<_> = calls.collect();
        let names = self
            .evaluation
            .at_call(function, variant, offset, &calls, object);
        let mut final_env = names.map_or_else(
            |_| self.evaluation.names_in(self.hash, object, variant),
            |analysis| analysis.final_env,
        );
        for (_, (name, operand)) in &self.bound {
            // Those of helpers have one.
            if !final_env.contains_key(name) {
                let value = self.evaluation.value(operand, &final_env);
                final_env.insert(name.clone(), (Some("String".to_string()), value));
            }
        }
        let names = AnalysisResult {
            return_value: Expr::Empty,
            final_env,
        };
        let is_choice = |operands: &Vec<&str>| {
            let bound = |operand| self.bound.iter().find(|(source, _)| *source == operand);
            operands.iter().any(|operand| {
                let name = bound(*operand).map_or("", |(_, (name, _))| name);
                [operand, name]
                    .iter()
                    .any(|name| reads_choice(name, &names.final_env))
            })
        };
        // Which values of two arguments belong together is not known.
        let choices = self.arguments.iter().filter(|operands| is_choice(operands));
        let is_unsure = self.evaluation.exact && choices.count() > 1;
        let arguments = self.arguments.iter().map(|operands| {
            if is_unsure && is_choice(operands) {
                return vec!["{$value}".to_string()];
            }
            let texts = combined(operands.iter().map(|operand| self.texts(operand, &names)));
            let mut values = Vec::new();
            for text in texts.iter().map(|parts| parts.concat()) {
                if !values.contains(&text) {
                    values.push(text);
                }
            }
            values
        });
        combined(arguments)
    }

    /// The texts of one operand.
    fn texts(&self, operand: &str, names: &AnalysisResult) -> Vec<String> {
        if let Some(text) = unquote(operand) {
            return vec![text.to_string()];
        }
        if operand.is_empty() || operand.parse::<f64>().is_ok() {
            return vec![operand.to_string()];
        }
        let evaluator = self.evaluation.evaluator;
        let mut bound = self.bound.iter();
        let bound = bound.find(|(source, (name, _))| {
            let value = names.final_env.get(name);
            *source == operand && value.is_some_and(|(_, value)| has_literal(value))
        });
        let template = match bound {
            Some((_, (name, _))) => name.clone(),
            _ if evaluator.env_lookup(operand).is_some() => format!("{{{operand}}}"),
            _ => operand.to_string(),
        };
        let value = names.final_env.get(&template);
        let has_value = value.is_some_and(|(_, value)| has_literal(value));
        let texts = evaluator.generate_uris(&template, names, self.values.enums);
        // Without a value, the source comes back.
        let is_source = |text: &String| {
            let text = without_holes(text);
            text.contains(['(', '"', '\'']) || is_name(operand) && text == operand
        };
        if texts.is_empty() || !has_value && texts.iter().any(is_source) {
            let name = if is_name(operand) { operand } else { "value" };
            return vec![format!("{{${name}}}")];
        }
        texts.iter().map(|text| marked(text)).collect()
    }
}

/// Is a part of `value` a text? A parameter without a value is its own name.
fn has_literal(value: &Expr) -> bool {
    match value {
        Expr::Literal(_) => has_text(value),
        Expr::Joined { vals } => vals.iter().any(has_literal),
        Expr::Concat(left, right) => has_literal(left) || has_literal(right),
        _ => false,
    }
}

/// `text` with its holes marked.
fn marked(text: &str) -> String {
    text_of(text).replace("{", "{$")
}

/// `text`, made of arguments, with its holes as in the source.
pub(crate) fn text_of(text: &str) -> String {
    text.replace("{$", "{")
}

/// Does `text` say more than that something is passed? Not `{base}/{path}`.
pub(super) fn is_known(text: &str) -> bool {
    without_holes(text).contains(char::is_alphanumeric)
}

/// Is there nothing but holes?
pub(super) fn is_unknown(text: &str) -> bool {
    !text.is_empty() && without_holes(text).is_empty()
}

fn is_name(source: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    source.chars().all(is_part)
}

fn without_holes(text: &str) -> String {
    let mut depth = 0usize;
    let outside = text.chars().filter(|c| {
        depth += usize::from(*c == '{');
        let is_outside = depth == 0;
        depth = depth.saturating_sub(usize::from(*c == '}'));
        is_outside
    });
    outside.collect()
}

/// Each combination of one value of every part.
fn combined<T: Clone>(parts: impl Iterator<Item = Vec<T>>) -> Vec<Vec<T>> {
    parts.fold(vec![vec![]], |all, values| {
        let longer = all.iter().flat_map(|before| {
            let values = values.iter();
            values.map(move |value| [&before[..], std::slice::from_ref(value)].concat())
        });
        longer.take(MAX_VALUES).collect()
    })
}
