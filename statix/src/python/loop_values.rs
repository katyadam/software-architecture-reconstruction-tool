//! The texts that a loop or a comprehension goes over.

use std::collections::HashSet;

use models::ir::ast::{Expr, Stmt};
use tree_sitter::Node;

use super::parser::{bind, bound_names, parse_expr};
use crate::util::{named_operands, node_text};

/// The names that `for` binds: unknown, or each text of `for url in ["a", "b"]`.
pub(super) fn loop_targets(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Vec<Stmt> {
    let Some(left) = node.child_by_field_name("left") else {
        return vec![];
    };
    let values = node
        .child_by_field_name("right")
        .filter(|_| left.kind() == "identifier")
        .and_then(|iterable| texts(iterable, source));
    bound_names(left, true, source)
        .into_iter()
        .map(|name| bind(name, values.clone().unwrap_or_default(), scope_vars))
        .collect()
}

/// The targets of the comprehension `node` that go over known texts.
pub(super) fn comprehension_targets(node: Node, source: &str) -> Vec<Stmt> {
    let clauses = named_operands(node).into_iter();
    let clauses = clauses.filter(|clause| clause.kind() == "for_in_clause");
    clauses
        .flat_map(|clause| loop_targets(clause, source, &mut HashSet::new()))
        .filter(|target| matches!(target, Stmt::Declaration { value, .. } if *value != Expr::Empty))
        .collect()
}

/// The elements of a list, set or tuple, also of one with a name; only string literals have a
/// value.
fn texts(node: Node, source: &str) -> Option<Expr> {
    let node = match node.kind() {
        "identifier" => assigned(node, source)?,
        _ => node,
    };
    if !matches!(node.kind(), "list" | "set" | "tuple" | "expression_list") {
        return None;
    }
    let vals = named_operands(node)
        .into_iter()
        .map(|element| match element.kind() {
            "string" | "concatenated_string" => parse_expr(element, source).unwrap_or_default(),
            _ => Expr::Empty,
        })
        .collect();
    Some(Expr::Joined { vals })
}

/// The only value that the innermost function that binds the variable `name`, or else the module,
/// gives it.
// ponytail: `NAMES.append(x)` and `global NAMES` elsewhere are not seen; they add values.
fn assigned<'t>(name: Node<'t>, source: &str) -> Option<Node<'t>> {
    let is_name = |node: Node| source[node.byte_range()] == source[name.byte_range()];
    let own = node_text(name, source).ok()?;
    let around = std::iter::successors(name.parent(), Node::parent);
    let scopes = around.filter(|n| matches!(n.kind(), "function_definition" | "module"));
    for scope in scopes {
        let parameters = scope.child_by_field_name("parameters");
        let mut bound = parameters.map_or(vec![], |p| bound_names(p, true, source));
        let body = scope.child_by_field_name("body").unwrap_or(scope);
        bound.extend(bound_names(body, false, source));
        match bound.iter().filter(|bound| **bound == own).count() {
            0 => continue,
            1 => {}
            _ => return None,
        }
        let mut pending = vec![body];
        while let Some(node) = pending.pop() {
            match node.kind() {
                "function_definition" | "class_definition" => {}
                "assignment" if node.child_by_field_name("left").is_some_and(is_name) => {
                    return node.child_by_field_name("right");
                }
                _ => pending.extend(named_operands(node)),
            }
        }
        return None;
    }
    None
}
