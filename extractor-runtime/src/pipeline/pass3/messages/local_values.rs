//! Values of local variables and expressions in the fields of message edges.

use std::collections::BTreeMap;

use models::{
    DestinationField, MessageEdge, ParsedCallable,
    ir::{
        ast::Expr,
        project::{Sited, TypedFileRecord},
    },
};
use statix::{
    expr::literals,
    objects::{MadeObject, Object},
    symbolic::has_text,
};

use crate::pipeline::pass3::{
    callables::FileEvaluation,
    captured::is_captured,
    environment::file_env::Env,
    messages::{
        expressions::is_composed,
        open_keys::{can_be_open, texts_known_in_part},
    },
    values::definitions::is_local,
};

/// What the fields of an edge need besides the variables of its function.
#[derive(Default)]
pub(super) struct Bound {
    /// The fields that are calls or other expressions, by their text.
    pub expressions: Vec<(String, Expr)>,
    /// The values of constants that the environment can't hold, by name.
    pub constants: Vec<(String, Expr)>,
}

impl Bound {
    /// Is `source` such a constant, or an expression that is no call?
    fn has(&self, source: &str) -> bool {
        let others = self.expressions.iter().filter(|(text, _)| !is_call(text));
        let mut known = self.constants.iter().chain(others);
        known.any(|(text, _)| text == source)
    }

    /// `names`, those at the call, with the values of all this. A constant that the
    /// object or a function around the call sets is another one.
    fn with_values(&self, mut names: Env, evaluation: &FileEvaluation<'_>) -> Env {
        for (name, value) in &self.constants {
            if names.get(name) == evaluation.env.get(name) {
                names.insert(name.clone(), (None, value.clone()));
            }
        }
        for (text, expression) in &self.expressions {
            // Those of helpers have one.
            if !names.contains_key(text) {
                let value = evaluation.value(expression, &names);
                names.insert(text.clone(), (None, value));
            }
        }
        names
    }
}

/// Whether a field of `edge` holds the name of a variable of its function, or an expression that
/// is no call.
pub(super) fn has_locals(edge: &MessageEdge, file: &TypedFileRecord) -> bool {
    let mut fields = local_fields(edge, file, &Object::new(), &Bound::default()).into_iter();
    fields.any(|(_, raw)| !is_call(raw))
}

/// Whether `raw` can be the call of a helper.
pub(super) fn is_call(raw: &str) -> bool {
    raw.ends_with(')') && !raw.starts_with(['"', '\'', '(']) && raw.contains('(')
}

/// Is `name` a variable of a function around that of `edge`, and not its own?
fn is_outer(name: &str, edge: &MessageEdge, file: &TypedFileRecord) -> bool {
    is_captured(name, &edge.function_hash, &file.callables) && !is_local(name, edge, file)
}

/// The fields of `edge` that hold the name of a variable of its function or one in `object` or
/// `bound`, or an expression.
fn local_fields<'e>(
    edge: &'e MessageEdge,
    file: &TypedFileRecord,
    object: &Object,
    bound: &Bound,
) -> Vec<(DestinationField, &'e str)> {
    let is_name = |raw: &str| raw.chars().all(|c| c.is_alphanumeric() || c == '_');
    DestinationField::ALL
        .into_iter()
        .filter_map(|field| Some((field, edge.field(field)?.trim())))
        .filter(|(_, raw)| {
            object.contains_key(*raw)
                || bound.has(raw)
                || is_call(raw)
                || is_name(raw) && (is_local(raw, edge, file) || is_outer(raw, edge, file))
                || is_composed(raw, edge, file)
        })
        .collect()
}

/// Whether a field of `edge` holds a name in one of `objects`.
pub(super) fn reads_objects(edge: &MessageEdge, objects: &[MadeObject]) -> bool {
    let mut fields = DestinationField::ALL
        .into_iter()
        .filter_map(|f| edge.field(f));
    fields.any(|raw| {
        objects
            .iter()
            .any(|(object, _)| object.contains_key(raw.trim()))
    })
}

pub(super) fn reads_locals(file: &TypedFileRecord) -> bool {
    let mut edges = file.raw_message_edges.iter();
    edges.any(|edge| {
        edge.offset.is_some()
            && !local_fields(edge, file, &Object::new(), &Bound::default()).is_empty()
    })
}

/// The values of `bound` that can stand in `fields`, if all are known.
fn known_values(bound: &Expr, fields: &[DestinationField]) -> Vec<String> {
    fn all_known(value: &Expr) -> bool {
        match value {
            Expr::Literal(_) => true,
            Expr::Joined { vals } => vals.iter().all(all_known),
            _ => false,
        }
    }
    if !all_known(bound) {
        return vec![];
    }
    let mut values = literals(std::slice::from_ref(bound));
    // The empty exchange is the default one. Quotes and holes are syntax in the source form
    // of a field.
    let default = fields == [DestinationField::Exchange];
    values.retain(|v| {
        (default && v.is_empty() || has_text(&Expr::Literal(v.clone())))
            && !v.contains(['"', '{', '}'])
    });
    values
}

/// `edge` once for each value that its local variables have at the call, as literals. A field
/// stays unless all its values are known. `variant`: its function, or one around it, with other
/// defaults. `object`: what it sees of the object that it runs on. `is_value(name, text)`: is it no
/// source text?
pub(super) fn with_local_values(
    edge: &Sited<MessageEdge>,
    (variant, object): (Option<&ParsedCallable>, &Object),
    file: &TypedFileRecord,
    evaluation: &FileEvaluation<'_>,
    bound: &Bound,
    is_value: impl Fn(&str, &str) -> bool,
) -> Vec<MessageEdge> {
    let unchanged = vec![edge.item.clone()];
    // Fields with the same variable have the same value.
    let mut variables: BTreeMap<&str, Vec<DestinationField>> = BTreeMap::new();
    for (field, name) in local_fields(edge, file, object, bound) {
        variables.entry(name).or_default().push(field);
    }
    if variables.is_empty() || edge.offset.is_none() {
        return unchanged;
    }
    let at_call = names_at(edge, (variant, object), evaluation, bound);
    if at_call.is_none() {
        // Its variables have no sure value then. Those from before it are known.
        variables.retain(|name, _| {
            object.contains_key(*name)
                || bound.has(name)
                || is_composed(name, edge, file)
                || is_outer(name, edge, file)
        });
        if variables.is_empty() {
            return unchanged;
        }
    }
    let names = at_call.unwrap_or_else(|| known_names(edge, (variant, object), file, evaluation));
    let names = bound.with_values(names, evaluation);
    let all = |in_part: bool| -> Vec<_> {
        let known = variables.iter().filter_map(|(name, fields)| {
            let (_, value) = names.get(*name)?;
            let mut values = match in_part && can_be_open(edge, fields) {
                true => texts_known_in_part(value),
                false => known_values(value, fields),
            };
            values.retain(|v| is_value(name, v));
            (!values.is_empty()).then(|| (values, fields.clone()))
        });
        known.collect()
    };
    // Then a key that is known in part must not hide the values of the exchange.
    let known = Some(all(true)).filter(|known| !has_several(known));
    combined(unchanged, known.unwrap_or_else(|| all(false)))
}

/// Can more than one of `variables` have several values?
fn has_several(variables: &[(Vec<String>, Vec<DestinationField>)]) -> bool {
    let several = variables.iter().filter(|(values, _)| values.len() > 1);
    several.count() > 1
}

/// `edges` once for each of the values of `variables`, which stand in those fields.
fn combined(
    mut edges: Vec<MessageEdge>,
    mut variables: Vec<(Vec<String>, Vec<DestinationField>)>,
) -> Vec<MessageEdge> {
    // Which values of two variables belong together is not known.
    if has_several(&variables) {
        variables.retain(|(values, _)| values.len() == 1);
    }
    for (values, fields) in variables {
        edges = edges
            .iter()
            .flat_map(|edge| values.iter().map(|value| with_value(edge, &fields, value)))
            .collect();
    }
    edges
}

/// The names that the function sees at the call of `edge`. `None` if it can't be evaluated.
fn names_at(
    edge: &Sited<MessageEdge>,
    (variant, object): (Option<&ParsedCallable>, &Object),
    evaluation: &FileEvaluation<'_>,
    bound: &Bound,
) -> Option<Env> {
    let function = (edge.function_name.as_str(), edge.function_hash.as_str());
    if function.0.is_empty() {
        // The module itself.
        return Some(evaluation.names_in(function.1, object, None));
    }
    let calls = &bound.expressions;
    let at_call = evaluation.at_call(function, variant, edge.offset, calls, object);
    at_call.ok().map(|analysis| analysis.final_env)
}

/// `names_at` for a function that can't be evaluated: what fails there is unknown.
fn known_names(
    edge: &Sited<MessageEdge>,
    (variant, object): (Option<&ParsedCallable>, &Object),
    file: &TypedFileRecord,
    evaluation: &FileEvaluation<'_>,
) -> Env {
    let hash = &edge.function_hash;
    let mut before = evaluation.names_in(hash, object, variant);
    let own = variant.filter(|v| v.metadata.hash == *hash);
    let function = own.cloned().or_else(|| evaluation.function(hash));
    let Some(function) = function else {
        return before;
    };
    before.retain(|name, _| object.contains_key(name) || is_outer(name, edge, file));
    let mut names = evaluation.names_at(&function, edge.offset, &before);
    names.extend(before);
    names
}

fn with_value(edge: &MessageEdge, fields: &[DestinationField], value: &str) -> MessageEdge {
    let mut edge = edge.clone();
    for field in fields {
        *edge.field_mut(*field) = Some(format!("\"{value}\""));
    }
    edge
}
