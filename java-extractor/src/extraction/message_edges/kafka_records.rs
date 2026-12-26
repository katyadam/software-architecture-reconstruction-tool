//! Kafka producers of messages that carry their topic: a `ProducerRecord`, or a Spring message with
//! the header `KafkaHeaders.TOPIC`.
//!
//! The producer is the code that names the topic, not the `send`: this one often only gets a
//! variable, or the result of a method.

use models::{
    MessageEdge, ParsedCallStatement,
    ir::{language::Language, project::Sited},
};
use tree_sitter::{Node, Tree};

use super::{
    kafka::{
        APACHE_KAFKA_PACKAGE_MARKER, PRODUCER_RECORD_MARKER, SPRING_KAFKA_PACKAGE_MARKER,
        topic_producer,
    },
    variable_types::DeclaredTypes,
};
use crate::extraction::{fields::descendants, spring_values::value_placeholders};

const RECORD: &[(&str, &str)] = &[(PRODUCER_RECORD_MARKER, APACHE_KAFKA_PACKAGE_MARKER)];
const HEADERS: &[(&str, &str)] = &[("KafkaHeaders", SPRING_KAFKA_PACKAGE_MARKER)];
const TOPIC_HEADER: &str = ".TOPIC";
const SET_HEADER: &str = "setHeader";
/// Fields of a syntax node where a variable is written, declared or only asked for something.
const NO_VALUE: &[&str] = &["name", "left", "object", "field"];

/// The producers among `calls`, one for each message that no test makes.
pub(super) fn identify(
    calls: &[ParsedCallStatement],
    tree: &Tree,
    code: &str,
    file_path: &str,
) -> Vec<Sited<MessageEdge>> {
    let mut names = RECORD.iter().chain(HEADERS);
    let has_message = names.any(|(name, _)| code.contains(name));
    if !has_message || Language::Java.is_test_path(file_path) {
        return Vec::new();
    }
    let root = tree.root_node();
    let declared = DeclaredTypes::from_tree(root, code);
    let placeholders = value_placeholders(code);
    let producers = calls.iter().filter_map(|call| {
        let span = &call.call_span;
        let (start, end) = (span.start_byte as usize, span.end_byte as usize);
        let node = root.descendant_for_byte_range(start, end)?;
        let topic = topic(node, call, code, &declared)?;
        let edge = topic_producer(topic, &placeholders, &call.metadata, file_path);
        Some(Sited::at(call, edge))
    });
    producers.collect()
}

/// The source text of the topic, if `call` at `node` makes a message with one.
fn topic<'c>(
    node: Node,
    call: &'c ParsedCallStatement,
    code: &str,
    declared: &DeclaredTypes,
) -> Option<&'c str> {
    let text = |field| Some(&code[node.child_by_field_name(field)?.byte_range()]);
    let mut arguments = call.metadata.arguments.iter().map(|a| a.value.as_str());
    let first = arguments.next()?;
    if node.kind() == "object_creation_expression" {
        let is_record = declared.names_one_of(text("type")?, RECORD) && is_passed_on(node, code);
        return is_record.then_some(first);
    }
    let headers = first.strip_suffix(TOPIC_HEADER)?;
    let is_topic = text("name")? == SET_HEADER && declared.names_one_of(headers, HEADERS);
    arguments.next().filter(|_| is_topic)
}

/// Does other code get the object that `node` creates? Which code does not matter: a record that is
/// only logged counts too, and so does one in a field.
fn is_passed_on(node: Node, code: &str) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        "parenthesized_expression" | "cast_expression" | "ternary_expression" => {
            is_passed_on(parent, code)
        }
        // `case A -> new ProducerRecord<>(..);` is the value of the `switch`.
        "expression_statement" => parent.parent().is_some_and(|p| p.kind() == "switch_rule"),
        "variable_declarator" => {
            let declaration = parent.parent();
            let local = declaration.filter(|d| d.kind() == "local_variable_declaration");
            let block = local.and_then(|d| d.parent());
            block.is_none_or(|block| {
                let mut nodes = descendants(block).into_iter();
                let variable = parent.child_by_field_name("name");
                let variable = variable.map(|v| &code[v.byte_range()]);
                nodes.any(|n| Some(&code[n.byte_range()]) == variable && is_value(n))
            })
        }
        _ => true,
    }
}

/// Is the variable `name` read as a whole, as in `send(r)` or `return r`?
fn is_value(name: Node) -> bool {
    let is_at = |field| name.parent()?.child_by_field_name(field);
    name.kind() == "identifier" && !NO_VALUE.iter().any(|field| is_at(field) == Some(name))
}
