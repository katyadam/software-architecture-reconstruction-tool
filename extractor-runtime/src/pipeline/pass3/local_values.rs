//! Values of local variables in the fields of message edges.

use std::collections::BTreeMap;

use models::{
    DestinationField, MessageEdge,
    ir::{
        ast::Expr,
        project::{Sited, TypedFileRecord},
    },
};
use statix::{expr::literals, symbolic::has_text};

use crate::pipeline::pass3::{callables::FileEvaluation, definitions::is_local};

/// Whether a field of `edge` holds the name of a variable of its function.
pub(super) fn has_locals(edge: &MessageEdge, file: &TypedFileRecord) -> bool {
    !local_fields(edge, file).is_empty()
}

/// The fields of `edge` that hold the name of a variable of its function.
fn local_fields<'e>(
    edge: &'e MessageEdge,
    file: &TypedFileRecord,
) -> Vec<(DestinationField, &'e str)> {
    let is_name = |raw: &str| raw.chars().all(|c| c.is_alphanumeric() || c == '_');
    DestinationField::ALL
        .into_iter()
        .filter_map(|field| Some((field, edge.field(field)?.trim())))
        .filter(|(_, raw)| is_name(raw) && is_local(raw, edge, file))
        .collect()
}

pub(super) fn reads_locals(file: &TypedFileRecord) -> bool {
    let mut edges = file.raw_message_edges.iter();
    edges.any(|edge| edge.offset.is_some() && has_locals(edge, file))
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
    if values.iter().any(|v| v.contains(['{', '}'])) {
        return vec![]; // A hole: that value is not known.
    }
    // The empty exchange is the default one. Quotes are syntax in the source form of a field.
    let default = fields == [DestinationField::Exchange];
    values.retain(|v| {
        (default && v.is_empty() || has_text(&Expr::Literal(v.clone()))) && !v.contains('"')
    });
    values
}

/// `edge` once for each value that its local variables have at the call, as literals. A field
/// stays unless all its values are known. `function_hash`: names its function, or a variant of it.
/// `is_value(name, text)`: is it no source text?
pub(super) fn with_local_values(
    edge: &Sited<MessageEdge>,
    function_hash: &str,
    file: &TypedFileRecord,
    evaluation: &FileEvaluation<'_>,
    is_value: impl Fn(&str, &str) -> bool,
) -> Vec<MessageEdge> {
    let unchanged = vec![edge.item.clone()];
    // Fields with the same variable have the same value.
    let mut variables: BTreeMap<&str, Vec<DestinationField>> = BTreeMap::new();
    for (field, name) in local_fields(edge, file) {
        variables.entry(name).or_default().push(field);
    }
    if variables.is_empty() || edge.offset.is_none() {
        return unchanged;
    }
    let name = &edge.function_name;
    let Ok(analysis) = evaluation.at_call(name, function_hash, edge.offset) else {
        return unchanged;
    };
    let values_of = |name: &str, fields: &[DestinationField]| {
        let bound = analysis.final_env.get(name);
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
    if variables
        .iter()
        .filter(|(values, _)| values.len() > 1)
        .count()
        > 1
    {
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

fn with_value(edge: &MessageEdge, fields: &[DestinationField], value: &str) -> MessageEdge {
    let mut edge = edge.clone();
    for field in fields {
        *edge.field_mut(*field) = Some(format!("\"{value}\""));
    }
    edge
}
