//! The values of the variable in a loop over a list of urls or paths.

use std::collections::HashMap;

use statix::{strings::normalize_whitespace, util::node_text_without_comments};
use tree_sitter::Node;

use crate::extraction::{
    message_edge_project::values::composite_items,
    shared::operands,
    source_form::{bound_source, evaluate_to_source, literal_content},
};

/// `u` of `for _, u := range urls`, and of `for u := range urls`.
pub(in crate::extraction) fn range_variable(node: Node<'_>) -> Option<Node<'_>> {
    let names = operands(node.child_by_field_name("left")?);
    names.into_iter().rfind(|name| name.kind() == "identifier")
}

/// The value of each element for `name`, the variable of the loop `node`, in source form; one that
/// is not known is the name. `None` if no element is a url or a path.
pub(in crate::extraction) fn elements(
    node: Node,
    code: &str,
    name: &str,
    scope: &HashMap<String, String>,
) -> Option<Vec<String>> {
    let list = node.child_by_field_name("right")?;
    let list = normalize_whitespace(&node_text_without_comments(list, code));
    let list = bound_source(&list, scope);
    if !list.starts_with('[') {
        return None;
    }
    let items = composite_items(&list).into_iter();
    let mut values: Vec<_> = items.map(|item| evaluate_to_source(&item, scope)).collect();
    if !values.iter().any(|value| is_url(value)) {
        return None;
    }
    let is_index = operands(node.child_by_field_name("left")?).len() == 1;
    for value in &mut values {
        if is_index || !is_url(value) {
            *value = name.to_string();
        }
    }
    Some(values)
}

fn is_url(value: &str) -> bool {
    let text = literal_content(value);
    (text.contains("://") || text.starts_with('/')) && !text.contains(['"', '`', '{'])
}
