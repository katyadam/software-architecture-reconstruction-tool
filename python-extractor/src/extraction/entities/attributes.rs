//! Attributes that code sets other than by `self.x = value` in a method.

use models::ir::syntax::{DeclaredClass, DeclaredTypes};
use statix::util::named_operands;
use tree_sitter::Node;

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
        let field = |name| node.child_by_field_name(name).map(text);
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

fn mark_own(class: &mut DeclaredClass, target: Node, name: String, is_self: bool) {
    let is_read = target.parent().is_some_and(|assignment| {
        assignment.kind() == "assignment"
            && assignment.child_by_field_name("left") == Some(target)
            && (assignment.child_by_field_name("right")).is_none_or(|r| r.kind() != "assignment")
            && assignment
                .parent()
                .is_some_and(|p| p.kind() == "expression_statement")
    });
    if !(is_self && is_read && is_in_method(target)) {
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
