//! RabbitMQ edges in loops over lists: one for each element.

use std::collections::HashSet;

use models::{DestinationField, MessageEdge, ParsedCallStatement, ir::project::Sited};

use super::identification::method_name;
use crate::extraction::{
    loops::declared_values::{Declared, Loop},
    message_edges::clean_java_value,
};

/// For one call: the lists of nested loops multiply.
const MAX_EDGES: usize = 256;

/// Methods of a `Channel` that take a queue. Any other method can bind the one that it gets.
const WITH_QUEUE: &[&str] = &["basicConsume", "queueBind", "queueDeclare"];

/// `edge` once for each element of the lists in `loops`.
pub(super) fn for_each_element(
    edge: Sited<MessageEdge>,
    loops: &[&Loop],
) -> Vec<Sited<MessageEdge>> {
    let mut found = vec![edge];
    for (name, elements) in loops {
        let fields = || {
            found
                .iter()
                .flat_map(|e| DestinationField::ALL.map(|f| e.field(f)))
        };
        // The element of an inner loop can be the variable of an outer one.
        if fields().any(|field| field == Some(name)) && found.len() * elements.len() <= MAX_EDGES {
            let of = |element| found.iter().map(move |edge| replaced(edge, name, element));
            found = elements.iter().copied().flat_map(of).collect();
        }
    }
    found
}

/// `edge` with `element` in each field that is `name`.
fn replaced(edge: &Sited<MessageEdge>, name: &str, element: &str) -> Sited<MessageEdge> {
    let (mut edge, element) = (edge.clone(), clean_java_value(element));
    if edge.destination == name {
        edge.destination = element.clone();
    }
    for field in DestinationField::ALL {
        if edge.field(field) == Some(name) {
            *edge.field_mut(field) = Some(element.clone()).filter(|text| !text.is_empty());
        }
    }
    edge
}

/// Gives a consumer for each element of the loops around it. The consumer also stays as it is, unless the
/// file with `calls` and `topology` binds all its queues and only these: other code can bind a queue by
/// the name of the variable.
pub(super) fn consumers<'d, 't>(
    topology: &[Sited<MessageEdge>],
    calls: &'d [ParsedCallStatement],
    declared: &'d Declared<'t>,
) -> impl Fn(Sited<MessageEdge>, &[&Loop]) -> Vec<Sited<MessageEdge>> + use<'d, 't> {
    // The source text of the queue, or of the constant with that name.
    let value = |edge: &Sited<MessageEdge>| {
        let queue = edge.queue.as_deref().unwrap_or_default();
        let constant = declared.values(queue).filter(|values| values.len() == 1);
        clean_java_value(constant.map_or(queue, |values| declared.text(values[0])))
    };
    let bound: HashSet<_> = topology.iter().map(value).collect();
    let others = calls.iter().map(|call| &call.metadata);
    let others = others.filter(|c| !WITH_QUEUE.contains(&&*method_name(&c.function_name)));
    let passed = others.flat_map(|call| &call.arguments);
    let passed: HashSet<_> = passed.map(|argument| argument.value.trim()).collect();
    move |consumer, loops| {
        let mut found = for_each_element(consumer.clone(), loops);
        let name = consumer.queue.as_deref().unwrap_or_default();
        let is_other = bound.contains(name) || passed.contains(name);
        let is_replaced = found.iter().all(|e| e.queue != consumer.queue);
        if is_replaced && (is_other || !found.iter().all(|e| bound.contains(&value(e)))) {
            found.push(consumer);
        }
        found
    }
}
