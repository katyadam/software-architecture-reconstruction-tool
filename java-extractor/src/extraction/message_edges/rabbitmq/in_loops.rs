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

/// What a file says about the queues that it binds, to tell if the variable of a loop is one.
pub(super) struct BoundQueues<'d> {
    declared: &'d Declared<'d>,
    bound: HashSet<String>,
    /// Variables that the file gives to other methods.
    passed: HashSet<&'d str>,
}

impl<'d> BoundQueues<'d> {
    pub fn new(
        topology: &[Sited<MessageEdge>],
        calls: &'d [ParsedCallStatement],
        declared: &'d Declared<'d>,
    ) -> Self {
        let others = calls.iter().map(|call| &call.metadata);
        let others = others.filter(|c| !WITH_QUEUE.contains(&&*method_name(&c.function_name)));
        let passed = others.flat_map(|call| &call.arguments);
        let bound = topology.iter().filter_map(|edge| edge.queue.as_deref());
        Self {
            declared,
            bound: bound.map(|queue| value(declared, queue)).collect(),
            passed: passed.map(|argument| argument.value.trim()).collect(),
        }
    }

    /// `consumer` for each element. It also stays as it is, unless the file binds all its queues and
    /// only these: other code can bind a queue by the name of the variable.
    pub fn consumers(
        &self,
        consumer: Sited<MessageEdge>,
        loops: &[&Loop],
    ) -> Vec<Sited<MessageEdge>> {
        let mut found = for_each_element(consumer.clone(), loops);
        let text = |e: &Sited<MessageEdge>| e.queue.clone().unwrap_or_default();
        let name = text(&consumer);
        let is_told = |e| self.bound.contains(&value(self.declared, &text(e)));
        let is_other = self.bound.contains(&name) || self.passed.contains(name.as_str());
        let is_replaced = found.iter().all(|e| e.queue != consumer.queue);
        if is_replaced && (is_other || !found.iter().all(is_told)) {
            found.push(consumer);
        }
        found
    }
}

/// The source text of `queue`, or of the constant with that name.
fn value(declared: &Declared, queue: &str) -> String {
    clean_java_value(declared.value_text(queue).unwrap_or(queue))
}
