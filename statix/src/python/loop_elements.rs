//! What a loop over a literal reads of its elements: its targets, or `s["url"]` of them.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use models::ir::ast::Expr;
use tree_sitter::Node;

use super::loop_values::{assigned, is_text};
use super::parser::{bound_names, parse_expr};
use crate::{strings::unquote, util::named_operands};

/// The variable that holds the value of `s["url"]`; the hole of an f-string has it by its source.
pub fn element_name(part: &str) -> String {
    part.replace(|c: char| !c.is_alphanumeric() && c != '_', "__")
}

/// What `s["url"]` is until [`settle`]; no variable has this name.
pub(super) fn element_mark(part: &str) -> String {
    format!("${}", element_name(part))
}

/// Gives each `s["url"]` in `value` its variable if `marks` has it. Else it is unknown.
pub(super) fn settle(value: &mut Expr, marks: &HashSet<String>) {
    let parts: Vec<&mut Expr> = match value {
        Expr::Var(mark) if mark.starts_with('$') => {
            let name = marks.contains(mark).then(|| mark.split_off(1));
            return *value = name.map_or(Expr::Empty, Expr::Var);
        }
        Expr::Concat(left, right) => vec![left, right],
        Expr::Attr { object, .. } => vec![object],
        Expr::StructLiteral { fields, .. } => fields.iter_mut().map(|(_, v)| v).collect(),
        Expr::Call {
            receiver: r, args, ..
        } => args.iter_mut().chain(r.as_deref_mut()).collect(),
        _ => vec![],
    };
    parts.into_iter().for_each(|part| settle(part, marks));
}

/// The values of each target and `s["url"]` in the loop `node`; none if it can combine two of them.
pub(super) fn values(node: Node, source: &str, marks: &HashSet<String>) -> BTreeMap<String, Expr> {
    let text = |node: Node| &source[node.byte_range()];
    let list = node.child_by_field_name("right");
    let list = list.filter(|list| !marks.contains(&list_mark(*list, source)));
    let known = list.and_then(|list| Some((rows(node, list, source)?, reads(node, source)?)));
    let (rows, reads) = known.unwrap_or_default();
    let mixed = reads.iter().filter(|(_, is_apart)| !is_apart);
    let mixed = BTreeSet::from_iter(mixed.map(|(part, _)| element_name(text(*part))));
    let found = reads.iter().filter_map(|(part, _)| {
        let object = part.child_by_field_name("value").unwrap_or(*part);
        let is_object = |name: &Node| text(*name) == text(object);
        let column = targets(node).iter().position(is_object);
        let value = |row: &Vec<Node>| {
            let mut value = *row
                .get(column?)
                .filter(|_| row.len() == targets(node).len())?;
            if let Some(key) = part.child_by_field_name("subscript") {
                value = entry(value, text(key), source)?;
            }
            is_text(&value).then(|| parse_expr(value, source).ok())?
        };
        let vals = Vec::from_iter(rows.iter().map(|row| value(row).unwrap_or_default()));
        let is_alone = mixed.iter().all(|name| *name == element_name(text(*part)));
        let is_known = is_alone && vals.iter().any(|value| *value != Expr::Empty);
        is_known.then(|| (text(*part).to_string(), Expr::Joined { vals }))
    });
    found.collect()
}

fn targets(node: Node) -> Vec<Node> {
    match node.child_by_field_name("left") {
        Some(left) if left.kind() == "identifier" => vec![left],
        left => left.map_or(vec![], named_operands),
    }
}

/// What each run of the loop gives its targets; nothing in a run where that is not known.
fn rows<'t>(node: Node, right: Node<'t>, source: &str) -> Option<Vec<Vec<Node<'t>>>> {
    let call = right.child_by_field_name("function");
    let field = |name| call.and_then(|call| call.child_by_field_name(name));
    let method = field("attribute").map_or("", |name| &source[name.byte_range()]);
    let mut list = field("object").unwrap_or(right);
    if list.kind() == "identifier" {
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
        match method {
            "items" => key.into_iter().chain(value).collect(),
            "values" => value.into_iter().collect(),
            _ if is_single => vec![element],
            _ if matches!(element.kind(), "tuple" | "list") => named_operands(element),
            _ => vec![],
        }
    };
    let elements = named_operands(list);
    // Generated URIs end there too: a longer list has no values, not only its first ones.
    (is_read && elements.len() <= 256).then(|| elements.into_iter().map(row).collect())
}

/// The value at the literal `key` of a dictionary: the last one counts, and `**more` can have it.
pub(super) fn entry<'t>(dictionary: Node<'t>, key: &str, source: &str) -> Option<Node<'t>> {
    for entry in named_operands(dictionary).into_iter().rev() {
        let own = entry.child_by_field_name("key")?;
        if unquote(&source[own.byte_range()])? == unquote(key)? {
            return entry.child_by_field_name("value");
        }
    }
    None
}

/// The marks of the lists whose elements code can change, in a loop or by another name.
pub(crate) fn changed_marks(module: Node, source: &str) -> HashSet<String> {
    let mark = |node: Node| list_mark(node, source);
    let mut nodes = descendants(module);
    nodes.retain(|n| n.kind() == "assignment" || n.kind().starts_with("for_"));
    let is_list = |n: &Node| matches!(n.kind(), "list" | "tuple" | "set" | "dictionary");
    let is_set = |n: &&Node| n.child_by_field_name("right").as_ref().is_some_and(is_list);
    let lists = nodes
        .iter()
        .filter(is_set)
        .filter_map(|n| n.child_by_field_name("left"));
    let lists = HashSet::<_>::from_iter(lists.map(mark));
    let mut changed = HashSet::new();
    for node in nodes {
        let is_loop = node.kind() != "assignment";
        let mut names = node
            .child_by_field_name("right")
            .map_or(vec![], descendants);
        // Another name is for the whole list: `other = S`, not `other = f(S)`.
        names.truncate(if is_loop { names.len() } else { 1 });
        names.retain(|n| (!is_loop || n.kind() == "identifier") && lists.contains(&mark(*n)));
        if !names.is_empty() && (!is_loop || reads(node, source).is_none()) {
            changed.extend(names.into_iter().map(mark));
        }
    }
    changed
}

/// For `S` and `S.items()` the same.
fn list_mark(list: Node, source: &str) -> String {
    let name = source[list.byte_range()].split('.').next();
    format!("$ {}", name.unwrap_or_default())
}

pub(super) fn descendants(node: Node) -> Vec<Node> {
    let (mut cursor, mut nodes, mut is_new) = (node.walk(), vec![], true);
    loop {
        nodes.extend(is_new.then(|| cursor.node()));
        is_new = is_new && cursor.goto_first_child() || cursor.goto_next_sibling();
        if !is_new && !cursor.goto_parent() {
            return nodes;
        }
    }
}

/// The targets and `s["url"]` in a loop, each with [`is_apart`]. `None` if it can change or skip one.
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
    let is_name = |n: &Node| n.kind() == "identifier" && names.iter().any(|name| name == text(*n));
    let mut parts = Vec::new();
    for node in descendants(scope).into_iter().filter(is_name) {
        let around = node.parent()?;
        let is_field = |name| around.child_by_field_name(name) == Some(node);
        if is_field("attribute") || is_field("name") || node == left || around == left {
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
                let key = node.child_by_field_name("subscript")?.byte_range();
                return key.contains(&part.start_byte()).then_some(true);
            }
            _ => node = around,
        }
    }
    Some(false)
}
