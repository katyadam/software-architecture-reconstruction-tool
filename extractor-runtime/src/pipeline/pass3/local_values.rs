//! Values of local variables in the fields of message edges.

use models::{
    DestinationField, MessageEdge,
    ir::{
        ast::Expr,
        project::{Sited, TypedFileRecord},
    },
};
use statix::{expr::literals, symbolic::has_text};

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

/// The known values of `bound` that can stand in `field`.
fn values_for(field: DestinationField, bound: &Expr) -> Vec<String> {
    let mut values = literals(std::slice::from_ref(bound));
    // The empty exchange is the default one. Quotes and holes are syntax in the source form
    // of a field.
    values.retain(|v| {
        let default = v.is_empty() && field == DestinationField::Exchange;
        (default || has_text(&Expr::Literal(v.clone()))) && !v.contains(['"', '{', '}'])
    });
    values
}

/// `edge` once for each value that its local variables have at the call, as literals. A field
/// without a value stays. `is_value(name, text)`: is it no source text?
pub(super) fn with_local_values(
    edge: &Sited<MessageEdge>,
    file: &TypedFileRecord,
    evaluation: &FileEvaluation<'_>,
    is_value: impl Fn(&str, &str) -> bool,
) -> Vec<MessageEdge> {
    let unchanged = vec![edge.item.clone()];
    let fields = local_fields(edge, file);
    if fields.is_empty() {
        return unchanged;
    }
    let (name, hash) = (&edge.function_name, &edge.function_hash);
    let Ok(analysis) = evaluation.at_call(name, hash, edge.offset, true) else {
        return unchanged;
    };
    let values_of = |field, name: &str| -> Vec<String> {
        let bound = analysis.final_env.get(name);
        let mut values = bound.map_or(vec![], |(_, value)| values_for(field, value));
        values.retain(|v| is_value(name, v));
        values
    };
    let mut fields: Vec<(DestinationField, Vec<String>)> = fields
        .into_iter()
        .map(|(field, name)| (field, values_of(field, name)))
        .filter(|(_, values)| !values.is_empty())
        .collect();
    // Which values of two fields belong together is not known.
    if fields.iter().filter(|(_, values)| values.len() > 1).count() > 1 {
        fields.retain(|(_, values)| values.len() == 1);
    }
    let mut edges = unchanged;
    for (field, values) in fields {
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
