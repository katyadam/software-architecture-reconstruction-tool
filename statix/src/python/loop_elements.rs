//! What a loop over a literal reads of its elements: `url` in `for name, url in URLS.items()`,
//! `s["url"]` in one over dictionaries.

use std::collections::BTreeMap;

use models::ir::ast::Expr;
use tree_sitter::Node;

use super::loop_values::{assigned, is_text};
use super::parser::{bound_names, parse_expr};
use crate::{strings::unquote, util::named_operands};

/// The variable that holds the value of `s["url"]`.
pub fn element_name(part: &str) -> String {
    part.replace(|c: char| !c.is_alphanumeric(), "_")
}

/// The values of each target and each `s["url"]` that the loop or clause `node` reads, by its
/// source. Which are of one element is not kept: if the loop can combine two, they have none.
pub(super) fn element_values(node: Node, source: &str) -> BTreeMap<String, Expr> {
    let text = |node: Node| &source[node.byte_range()];
    // Generated URIs end there too: a longer list has no values, not only its first ones.
    let rows = rows(node, source).filter(|rows| rows.len() <= 256);
    let (rows, reads) = rows.zip(reads(node, source)).unwrap_or_default();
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
            parse_expr(value, source).ok().filter(|_| is_text(&value))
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
    if list.kind() == "identifier" {
        list = assigned(list, source).filter(|_| !changes_elements(right, source))?;
    }
    let is_single = node.child_by_field_name("left")?.kind() == "identifier";
    let is_read = match list.kind() {
        "list" | "tuple" | "set" => method.is_empty(),
        "dictionary" => method == "values" && is_single || method == "items" && !is_single,
        _ => false,
    };
    let row = |element: Node<'t>| {
        let sides = ["key", "value"].map(|side| element.child_by_field_name(side));
        let row = match method {
            "items" => sides.into_iter().flatten().collect(),
            "values" => sides[1].into_iter().collect(),
            _ if is_single => vec![element],
            _ => named_operands(element),
        };
        let is_known = row.len() == targets(node).len();
        if is_known { row } else { vec![] }
    };
    is_read.then(|| named_operands(list).into_iter().map(row).collect())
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

/// Can code change the elements of the variable in `iterable`, in a loop or by another name?
fn changes_elements(iterable: Node, source: &str) -> bool {
    let name = |node: Node| source[node.byte_range()].split('.').next();
    let over = |node: Node| node.child_by_field_name("right").and_then(name);
    let module = std::iter::successors(Some(iterable), Node::parent).last();
    let mut nodes = descendants(module.unwrap_or(iterable)).into_iter();
    nodes.any(|node| over(node) == name(iterable) && reads(node, source).is_none())
}

fn descendants(node: Node) -> Vec<Node> {
    let mut nodes = vec![node];
    let mut at = 0;
    while let Some(node) = nodes.get(at) {
        nodes.extend(named_operands(*node));
        at += 1;
    }
    nodes
}

/// The targets and `s["url"]` that the loop reads, each with whether it is apart from the others:
/// see [`is_apart`]. `None` if the loop can change them, or leave out a run because of them.
fn reads<'t>(node: Node<'t>, source: &str) -> Option<Vec<(Node<'t>, bool)>> {
    let text = |node: Node| &source[node.byte_range()];
    let left = node.child_by_field_name("left")?;
    let names = bound_names(left, true, source);
    let (scope, own) = match node.kind() {
        "for_in_clause" => (node.parent()?, names.len()),
        _ => (node.child_by_field_name("body")?, 0),
    };
    let bound = bound_names(scope, false, source).into_iter();
    if bound.filter(|name| names.contains(name)).count() > own {
        return None;
    }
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
        let is_part = is_field("value") && key.is_some_and(|key| key.kind() == "string");
        let part = if is_part { around } else { node };
        parts.push((part, is_apart(part, scope, source)?));
    }
    Some(parts)
}

/// Can `part` not get into a text? So in `out[name] = x` and `print(name)`. `None`: see [`reads`].
fn is_apart(part: Node, scope: Node, source: &str) -> Option<bool> {
    let mut node = part;
    while node != scope {
        let around = node.parent()?;
        let is_field = |name| around.child_by_field_name(name) == Some(node);
        match around.kind() {
            "if_clause" | "conditional_expression" | "delete_statement" => return None,
            "comparison_operator" | "boolean_operator" | "not_operator" => return None,
            _ if is_field("condition") || is_field("subject") => return None,
            "assignment" | "augmented_assignment" if is_field("left") => {
                return (node.kind() == "subscript" && node != part).then_some(true);
            }
            "call" if source[around.byte_range()].starts_with("print(") => return Some(true),
            _ => node = around,
        }
    }
    Some(false)
}
