//! Attributes that code sets other than by `self.x = value` in a method.

use models::ir::syntax::{DeclaredClass, DeclaredTypes};
use statix::{strings::unquote, util::named_operands};
use tree_sitter::Node;

/// Stands for every attribute of the object.
pub const ALL_ATTRIBUTES: &str = "__dict__";

/// Adds those of the own object to `unread` of its class, those of other objects to `assigned`.
pub fn mark_assigned(types: &mut DeclaredTypes, root: Node, code: &str) {
    let text = |node: Node| code[node.byte_range()].to_string();
    let mut pending = vec![(root, false)];
    while let Some((node, is_target)) = pending.pop() {
        let target = match node.kind() {
            "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause" => {
                node.child_by_field_name("left")
            }
            "as_pattern" => node.child_by_field_name("alias"),
            _ => None,
        };
        // `a.b.c = 1` and `a.b[0] = 1` do not set `b`.
        let is_inner = matches!(node.kind(), "attribute" | "subscript");
        pending.extend(named_operands(node).into_iter().map(|child| {
            let is_part = is_target && !is_inner;
            (child, is_part || Some(child) == target)
        }));
        if let Some((object, name)) = set_by_call(node, code) {
            mark(types, node, object, name, code);
        }
        let field = |name| node.child_by_field_name(name).map(text);
        if is_target && field("value").is_some_and(|v| v == "self.__dict__") {
            mark(types, node, "self", ALL_ATTRIBUTES.to_string(), code);
        }
        let (true, Some(object), Some(name)) = (is_target, field("object"), field("attribute"))
        else {
            continue;
        };
        match own_class(node, code).and_then(|class| types.classes.get_mut(class)) {
            Some(class) if object == "self" || object == "cls" => {
                mark_own(class, node, name, object == "self");
            }
            _ => {
                types.assigned.insert(name);
            }
        }
    }
}

/// Marks the attribute `name` of `object` that `node` sets.
fn mark(types: &mut DeclaredTypes, node: Node, object: &str, name: String, code: &str) {
    let class = own_class(node, code).and_then(|class| types.classes.get_mut(class));
    match class {
        Some(class) if object == "self" || object == "cls" => class.unread.insert(name),
        _ => name != ALL_ATTRIBUTES && types.assigned.insert(name),
    };
}

/// The object and the attribute that `setattr(object, "name", value)` or
/// `object.__dict__.update(..)` sets.
fn set_by_call<'c>(node: Node, code: &'c str) -> Option<(&'c str, String)> {
    let text = |node: Node| &code[node.byte_range()];
    let function = text(node.child_by_field_name("function")?);
    if let Some(object) = function.strip_suffix(".__dict__.update") {
        return Some((object, ALL_ATTRIBUTES.to_string()));
    }
    let arguments = named_operands(node.child_by_field_name("arguments")?);
    let (true, [object, name, _]) = (function == "setattr", &arguments[..]) else {
        return None;
    };
    let name = unquote(text(*name));
    Some((text(*object), name.unwrap_or(ALL_ATTRIBUTES).to_string()))
}

fn mark_own(class: &mut DeclaredClass, target: Node, name: String, is_self: bool) {
    let is_read = target.parent().is_some_and(|assignment| {
        assignment.kind() == "assignment"
            && assignment.child_by_field_name("left") == Some(target)
            && (assignment.child_by_field_name("right")).is_none_or(|r| r.kind() != "assignment")
            && assignment
                .parent()
                .is_some_and(|p| p.kind() == "expression_statement")
    });
    if !(is_self && is_read && is_in_method(target)) || name == ALL_ATTRIBUTES {
        class.unread.insert(name);
    }
}

/// Is the function around `node` a method itself, not one inside it?
fn is_in_method(node: Node) -> bool {
    let function = above(node, "function_definition");
    let around = function.and_then(|function| above_any(function, &KINDS));
    around.is_some_and(|around| around.kind() == "class_definition")
}

const KINDS: [&str; 2] = ["function_definition", "class_definition"];

fn above<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    above_any(node, &[kind])
}

fn above_any<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut parent = node.parent();
    while let Some(node) = parent.filter(|p| !kinds.contains(&p.kind())) {
        parent = node.parent();
    }
    parent
}

fn own_class<'c>(node: Node, code: &'c str) -> Option<&'c str> {
    let name = above(node, "class_definition")?.child_by_field_name("name")?;
    Some(&code[name.byte_range()])
}
