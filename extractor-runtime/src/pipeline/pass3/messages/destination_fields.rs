//! The source texts that say where a message edge goes, and the function they stand in.

use models::{
    AssignmentKey, CallStatement, DestinationField, MessageDestinationKind, MessageEdge, Scope,
    ir::project::TypedFileRecord,
};
use statix::bindings::is_made_of;

use crate::pipeline::pass3::{
    captured::functions_around,
    messages::{expressions::is_composed, local_values::is_call, open_keys::is_made_key},
};

/// `edge` as one of the function that `origin` is in, if that is in another file: a service that
/// only shares the file of `edge` does not send it.
pub(super) fn sent_from(edge: MessageEdge, origin: &MessageEdge) -> MessageEdge {
    match edge.file_path == origin.file_path {
        true => edge,
        false => MessageEdge {
            file_path: origin.file_path.clone(),
            function_name: origin.function_name.clone(),
            function_hash: origin.function_hash.clone(),
            call_arguments: origin.call_arguments.clone(),
            ..edge
        },
    }
}

/// `edge` as one of the function around `call`, with only `fields`.
pub(super) fn with_fields(
    edge: MessageEdge,
    fields: &[(DestinationField, String)],
    call: &CallStatement,
) -> MessageEdge {
    let mut edge = MessageEdge {
        destination_kind: MessageDestinationKind::Topic,
        topic: None,
        queue: None,
        exchange: None,
        routing_key: None,
        function_name: call.enclosing_function_name.clone().unwrap_or_default(),
        function_hash: call.enclosing_function_hash.clone().unwrap_or_default(),
        call_arguments: call.arguments.clone(),
        ..edge
    };
    for (field, source) in fields {
        *edge.field_mut(*field) = Some(source.clone());
    }
    edge
}

/// The source text of each destination field.
pub(super) fn fields_of(edge: &MessageEdge) -> impl Iterator<Item = &str> {
    let fields = DestinationField::ALL.into_iter();
    fields.filter_map(|field| edge.field(field)).map(str::trim)
}

/// Is `parameter` a destination of `edge`, or a part of an expression that gives one?
pub(super) fn is_read(parameter: &str, edge: &MessageEdge, file: &TypedFileRecord) -> bool {
    let is_field = |field| {
        field == parameter
            || mentions(field, parameter)
                && (is_call(field)
                    || is_composed(field, edge, file)
                    || edge.exchange.is_none() && is_made_key(field, edge))
    };
    fields_of(edge).any(is_field)
}

/// Is a destination of `edge` a key or a variable whose value is made of `parameter`?
pub(super) fn is_source(parameter: &str, edge: &MessageEdge, file: &TypedFileRecord) -> bool {
    let is_made = |field: &str| {
        let assignment = file.assignments.get(&AssignmentKey {
            scope: Scope::Function(edge.function_name.clone()),
            variable_name: field.to_string(),
        });
        is_made_key(field, edge) && mentions(field, parameter)
            || assignment.is_some_and(|a| mentions(&a.value, parameter))
            || functions_around(&edge.function_hash, &file.callables)
                .any(|(outer, _)| is_made_of(&outer.ast.statements, field, parameter))
    };
    fields_of(edge).any(is_made)
}

fn mentions(source: &str, name: &str) -> bool {
    let in_name = |c: char| c.is_alphanumeric() || c == '_';
    source.split(|c| !in_name(c)).any(|word| word == name)
}
