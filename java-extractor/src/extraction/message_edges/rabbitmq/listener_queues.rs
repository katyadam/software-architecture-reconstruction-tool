//! The queues that a `@RabbitListener` annotation names.

use tree_sitter::Node;

use crate::extraction::message_edges::clean_java_value;

const JAVA_ANNOTATION_NODE: &str = "annotation";
const JAVA_MARKER_ANNOTATION_NODE: &str = "marker_annotation";
const RABBIT_QUEUE_KEY: &str = "queues";
const RABBIT_VALUE_KEY: &str = "value";

pub(super) fn annotations_from_modifiers(modifiers_node: Node, code: &str) -> Vec<String> {
    let mut annotations = Vec::new();
    let mut cursor = modifiers_node.walk();
    for child in modifiers_node.children(&mut cursor) {
        if child.kind() == JAVA_ANNOTATION_NODE || child.kind() == JAVA_MARKER_ANNOTATION_NODE {
            annotations.push(code[child.start_byte()..child.end_byte()].to_string());
        }
    }
    annotations
}

pub(super) fn extract_rabbit_listener_queues(annotation: &str) -> Vec<String> {
    let Some(start) = annotation.find('(') else {
        return Vec::new();
    };
    let Some(end) = annotation.rfind(')') else {
        return Vec::new();
    };
    let inside = annotation[start + 1..end].trim();
    if inside.is_empty() {
        return Vec::new();
    }

    let value = if let Some((name, value)) = inside.split_once('=') {
        let name = name.trim();
        if name != RABBIT_QUEUE_KEY && name != RABBIT_VALUE_KEY {
            return Vec::new();
        }
        value.trim()
    } else {
        inside
    };

    split_annotation_values(value)
        .into_iter()
        .map(|v| clean_java_value(&v))
        .filter(|v| !v.is_empty())
        .collect()
}

fn split_annotation_values(value: &str) -> Vec<String> {
    let value = value.trim();
    let value = statix::strings::strip_outer_delimiters(value, '{', '}');
    statix::strings::split_at_top_level(value, &[','], &[('(', ')'), ('{', '}')])
}
