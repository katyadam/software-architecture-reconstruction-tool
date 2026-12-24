//! Values of local variables in the fields of message edges.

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
    callables::FileEvaluation, environment::file_env::Env, values::definitions::is_local,
};

/// Whether a field of `edge` holds the name of a variable of its function.
pub(super) fn has_locals(edge: &MessageEdge, file: &TypedFileRecord) -> bool {
    let mut fields = local_fields(edge, file, &Object::new()).into_iter();
    fields.any(|(_, raw)| !is_call(raw))
}

/// Whether `raw` can be the call of a helper.
pub(super) fn is_call(raw: &str) -> bool {
    raw.ends_with(')') && !raw.starts_with(['"', '\'', '(']) && raw.contains('(')
}

/// The fields of `edge` that hold the name of a variable of its function or one in `object`, or
/// a call.
fn local_fields<'e>(
    edge: &'e MessageEdge,
    file: &TypedFileRecord,
    object: &Object,
) -> Vec<(DestinationField, &'e str)> {
    let is_name = |raw: &str| raw.chars().all(|c| c.is_alphanumeric() || c == '_');
    DestinationField::ALL
        .into_iter()
        .filter_map(|field| Some((field, edge.field(field)?.trim())))
        .filter(|(_, raw)| {
            object.contains_key(*raw) || is_call(raw) || is_name(raw) && is_local(raw, edge, file)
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
    edges.any(|edge| edge.offset.is_some() && !local_fields(edge, file, &Object::new()).is_empty())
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
/// stays unless all its values are known. `variant`: its function with other defaults. `object`:
/// what that sees of the object that it runs on. `calls`: the fields that are bound calls, by
/// their text.
/// `is_value(name, text)`: is it no source text?
pub(super) fn with_local_values(
    edge: &Sited<MessageEdge>,
    (variant, object): (Option<&ParsedCallable>, &Object),
    file: &TypedFileRecord,
    evaluation: &FileEvaluation<'_>,
    calls: &[(String, Expr)],
    is_value: impl Fn(&str, &str) -> bool,
) -> Vec<MessageEdge> {
    let unchanged = vec![edge.item.clone()];
    // Fields with the same variable have the same value.
    let mut variables: BTreeMap<&str, Vec<DestinationField>> = BTreeMap::new();
    for (field, name) in local_fields(edge, file, object) {
        variables.entry(name).or_default().push(field);
    }
    if variables.is_empty() || edge.offset.is_none() {
        return unchanged;
    }
    let names = names_at(edge, (variant, object), evaluation, calls);
    if names.is_none() {
        // Of an object, the values from before the function are known.
        variables.retain(|name, _| object.contains_key(*name));
    }
    let names = names.unwrap_or_else(|| evaluation.names_in(&edge.function_hash, object));
    let values_of = |name: &str, fields: &[DestinationField]| {
        let bound = names.get(name);
        let mut values = bound.map_or(vec![], |(_, value)| known_values(value, fields));
        values.retain(|v| is_value(name, v));
        values
    };
    let mut variables: Vec<(Vec<String>, Vec<DestinationField>)> = variables
        .into_iter()
        .map(|(name, fields)| (values_of(name, &fields), fields))
        .filter(|(values, _)| !values.is_empty())
        .collect();
    // Which values of two variables belong together is not known.
    let several = variables.iter().filter(|(values, _)| values.len() > 1);
    if several.count() > 1 {
        variables.retain(|(values, _)| values.len() == 1);
    }
    let mut edges = unchanged;
    for (values, fields) in variables {
        edges = edges
            .iter()
            .flat_map(|edge| values.iter().map(|value| with_value(edge, &fields, value)))
            .collect();
    }
    edges
}

/// The names that the function sees at the call of `edge`, and the values of `calls` there.
/// `None` if it can't be evaluated.
fn names_at(
    edge: &Sited<MessageEdge>,
    (variant, object): (Option<&ParsedCallable>, &Object),
    evaluation: &FileEvaluation<'_>,
    calls: &[(String, Expr)],
) -> Option<Env> {
    let name = &edge.function_name;
    if !name.is_empty() {
        let function = (name.as_str(), edge.function_hash.as_str());
        let at_call = evaluation.at_call(function, variant, edge.offset, calls, object);
        return at_call.ok().map(|analysis| analysis.final_env);
    }
    // The module itself.
    let mut names = evaluation.names_in(&edge.function_hash, object);
    for (text, call) in calls {
        let value = evaluation.value(call, &names);
        names.insert(text.clone(), (None, value));
    }
    Some(names)
}

fn with_value(edge: &MessageEdge, fields: &[DestinationField], value: &str) -> MessageEdge {
    let mut edge = edge.clone();
    for field in fields {
        *edge.field_mut(*field) = Some(format!("\"{value}\""));
    }
    edge
}
