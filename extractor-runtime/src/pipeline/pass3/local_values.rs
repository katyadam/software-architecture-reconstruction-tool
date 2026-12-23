//! Values of local variables in the fields of message edges.

use models::{
    DestinationField, MessageEdge,
    ir::project::{Sited, TypedFileRecord},
};
use statix::expr::literals;

use crate::pipeline::pass3::{callables::FileEvaluation, definitions::is_local};

/// The fields of `edge` that hold the name of a variable of its function.
fn local_fields<'e>(
    edge: &'e Sited<MessageEdge>,
    file: &TypedFileRecord,
) -> Vec<(DestinationField, &'e str)> {
    if edge.offset.is_none() {
        return vec![];
    }
    let is_name = |raw: &str| raw.chars().all(|c| c.is_alphanumeric() || c == '_');
    DestinationField::ALL
        .into_iter()
        .filter_map(|field| Some((field, edge.field(field)?.trim())))
        .filter(|(_, raw)| is_name(raw) && is_local(raw, edge, file))
        .collect()
}

pub(super) fn reads_locals(file: &TypedFileRecord) -> bool {
    let mut edges = file.raw_message_edges.iter();
    edges.any(|edge| !local_fields(edge, file).is_empty())
}

/// `edge` once for each value that its local variables have at the call, as literals. A field
/// without a value stays. `is_value(name, text)`: is it no source text?
pub(super) fn with_local_values(
    edge: &Sited<MessageEdge>,
    file: &TypedFileRecord,
    evaluation: &FileEvaluation<'_>,
    is_value: impl Fn(&str, &str) -> bool,
) -> Vec<MessageEdge> {
    let mut edges = vec![edge.item.clone()];
    let fields = local_fields(edge, file);
    if fields.is_empty() {
        return edges;
    }
    let Ok(analysis) = evaluation.at_call(&edge.function_name, &edge.function_hash, edge.offset)
    else {
        return edges;
    };
    for (field, name) in fields {
        let bound = analysis.final_env.get(name).map(|(_, value)| value);
        let mut values = literals(bound.map_or(&[], std::slice::from_ref));
        // Quotes and holes are syntax in the source form of a field.
        values.retain(|v| !v.is_empty() && !v.contains(['"', '{']) && is_value(name, v));
        if values.is_empty() {
            continue;
        }
        let with = |edge: &MessageEdge, value: &String| {
            let mut edge = edge.clone();
            *edge.field_mut(field) = Some(format!("\"{value}\""));
            edge
        };
        edges = edges
            .iter()
            .flat_map(|edge| values.iter().map(move |value| with(edge, value)))
            .collect();
    }
    edges
}
