//! What a loop over a literal reads of its elements: its targets, or `s["url"]` of them.

use std::collections::BTreeMap;

use models::ir::ast::Expr;
use tree_sitter::Node;

use super::loop_values::{assigned, is_text};
use super::parser::{bound_names, parse_expr};
use crate::{strings::unquote, util::named_operands};

/// The variable that holds the value of `s["url"]`; the hole of an f-string has it by its source.
pub fn element_name(part: &str) -> String {
    part.replace(|c: char| !c.is_alphanumeric() && c != '_', "__")
}

/// The values of each target and each `s["url"]` that the loop or clause `node` reads, by its
/// source. Which are of one element is not kept: if the loop can combine two, they have none.
pub(super) fn element_values(node: Node, source: &str) -> BTreeMap<String, Expr> {
    let text = |node: Node| &source[node.byte_range()];
    let known = rows(node, source).and_then(|rows| Some((rows, reads(node, source)?)));
    let (rows, reads) = known.unwrap_or_default();
    let mut found = BTreeMap::new();
    for (part, _) in &reads {
        let is_same = |other: Node| element_name(text(other)) == element_name(text(*part));
        let object = part.child_by_field_name("value").unwrap_or(*part);
        let is_object = |name: &Node| text(*name) == text(object);
        let column = targets(node).iter().position(is_object);
        let value = |row: &Vec<Node>| {
            let mut value = *row.get(column?)?;
            if let Some(key) = part.child_by_field_name("subscript") {
                value = entry(value, text(key), source)?;
            }
            is_text(&value).then(|| parse_expr(value, source).ok())?
        };
        let vals = Vec::from_iter(rows.iter().map(|row| value(row).unwrap_or_default()));
        let is_alone = reads.iter().all(|(other, apart)| *apart || is_same(*other));
        if is_alone && vals.iter().any(|value| *value != Expr::Empty) {
            found.insert(text(*part).to_string(), Expr::Joined { vals });
        }
    }
    found
}

/// The variable for the subscript `node`, if a loop around it gives it values.
pub(super) fn element_variable(node: Node, source: &str) -> Option<String> {
    let part = &source[node.byte_range()];
    let mut around = std::iter::successors(node.parent(), Node::parent)
        .take_while(|n| !matches!(n.kind(), "function_definition" | "lambda"));
    let is_known = around.any(|node| element_values(node, source).contains_key(part));
    is_known.then(|| element_name(part))
}

fn targets(node: Node) -> Vec<Node> {
    match node.child_by_field_name("left") {
        Some(left) if left.kind() == "identifier" => vec![left],
        left => left.map_or(vec![], named_operands),
    }
}

/// What each run of the loop gives its targets; nothing in a run where that is not known.
fn rows<'t>(node: Node<'t>, source: &str) -> Option<Vec<Vec<Node<'t>>>> {
    let right = node.child_by_field_name("right")?;
    let call = right.child_by_field_name("function");
    let field = |name| call.and_then(|call| call.child_by_field_name(name));
    let method = field("attribute").map_or("", |name| &source[name.byte_range()]);
    let mut list = field("object").unwrap_or(right);
    let name = list;
    if name.kind() == "identifier" {
        list = assigned(list, source)?;
    }
    let is_single = node.child_by_field_name("left")?.kind() == "identifier";
    let is_read = match list.kind() {
        "list" | "tuple" | "set" => method.is_empty(),
        "dictionary" => method == "values" && is_single || method == "items" && !is_single,
        _ => false,
    };
    let row = |element: Node<'t>| {
        let key = element.child_by_field_name("key");
        let value = key.and_then(|key| entry(list, &source[key.byte_range()], source));
        let row = match method {
            "items" => key.into_iter().chain(value).collect(),
            "values" => value.into_iter().collect(),
            _ if is_single => vec![element],
            _ => named_operands(element),
        };
        let has_parts = matches!(element.kind(), "tuple" | "list" | "pair");
        let is_known = row.len() == targets(node).len() && (is_single || has_parts);
        if is_known { row } else { vec![] }
    };
    let elements = named_operands(list);
    // Generated URIs end there too: a longer list has no values, not only its first ones.
    let is_read = is_read && elements.len() <= 256 && !changes_elements(name, source);
    is_read.then(|| elements.into_iter().map(row).collect())
}

/// The value at the literal `key` of a dictionary: the last one counts, and `**more` can have it.
fn entry<'t>(dictionary: Node<'t>, key: &str, source: &str) -> Option<Node<'t>> {
    for entry in named_operands(dictionary).into_iter().rev() {
        let own = entry.child_by_field_name("key")?;
        if unquote(&source[own.byte_range()])? == unquote(key)? {
            return entry.child_by_field_name("value");
        }
    }
    None
}

/// Can code change the elements of the variable `list`, in a loop or by another name?
fn changes_elements(list: Node, source: &str) -> bool {
    let name = &source[list.byte_range()];
    let is_over = |node: Node| match node.child_by_field_name("right") {
        Some(right) if node.kind().starts_with("for") => super::blocks::reads(right, name, source),
        Some(right) => source[right.byte_range()].split('.').next() == Some(name),
        None => false,
    };
    let is_kept = |node: Node| node.kind() != "assignment" && reads(node, source).is_some();
    let module = std::iter::successors(Some(list), Node::parent).last();
    let mut nodes = descendants(module.unwrap_or(list)).into_iter();
    nodes.any(|node| is_over(node) && !is_kept(node))
}

fn descendants(node: Node) -> Vec<Node> {
    let below = named_operands(node).into_iter().flat_map(descendants);
    std::iter::once(node).chain(below).collect()
}

/// The targets and `s["url"]` that the loop reads, each with whether it is apart from the others:
/// see [`is_apart`]. `None` if the loop can change them, or leave out a run because of them.
fn reads<'t>(node: Node<'t>, source: &str) -> Option<Vec<(Node<'t>, bool)>> {
    let text = |node: Node| &source[node.byte_range()];
    let left = node.child_by_field_name("left")?;
    let names = bound_names(left, true, source);
    let is_clause = node.kind() == "for_in_clause";
    let scope = if is_clause { node.parent()? } else { node };
    let bound = bound_names(scope, false, source).into_iter();
    if bound.filter(|name| names.contains(name)).count() > names.len() {
        return None;
    }
    // Only its quotes are replaced, so no other key has the same variable.
    let is_word = |key: Node| element_name(text(key)).len() == text(key).len() + 2;
    let mut parts = Vec::new();
    for node in descendants(scope) {
        let around = node.parent()?;
        let is_field = |name| around.child_by_field_name(name) == Some(node);
        let is_label = is_field("attribute") || is_field("name");
        let is_name = node.kind() == "identifier" && names.iter().any(|name| name == text(node));
        if !is_name || is_label || node == left || around == left {
            continue;
        }
        let method = around.child_by_field_name("attribute").map(text);
        if let Some("clear" | "pop" | "popitem" | "setdefault" | "update") = method {
            return None;
        }
        let key = around.child_by_field_name("subscript");
        let is_part = is_field("value") && key.is_some_and(is_word);
        let part = if is_part { around } else { node };
        parts.push((part, is_apart(part, scope)?));
    }
    Some(parts)
}

/// Can `part` not get into a text? So in `out[name] = x`. `None`: see [`reads`].
fn is_apart(part: Node, scope: Node) -> Option<bool> {
    let mut node = part;
    while node != scope {
        let around = node.parent()?;
        let is_field = |name| around.child_by_field_name(name) == Some(node);
        match around.kind() {
            "if_clause" | "conditional_expression" | "delete_statement" => return None,
            "comparison_operator" | "boolean_operator" | "not_operator" => return None,
            _ if is_field("condition") || is_field("subject") => return None,
            "assignment" | "augmented_assignment" if is_field("left") => {
                let key = node.child_by_field_name("subscript")?;
                let is_key = key.byte_range().contains(&part.start_byte());
                return is_key.then_some(true);
            }
            _ => node = around,
        }
    }
    Some(false)
}
