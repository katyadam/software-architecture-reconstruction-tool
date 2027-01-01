//! The texts that a loop or a comprehension goes over.

use std::collections::{BTreeMap, HashSet};

use models::ir::ast::{Expr, Stmt};
use tree_sitter::Node;

use super::loop_elements::{self, element_name};
use super::parser::{bind, bound_names, parse_expr};
use crate::util::{named_operands, node_text};

/// The names that `for` binds: unknown, or each text of `for url in ["a", "b"]`.
pub(super) fn loop_targets(
    node: Node,
    source: &str,
    mut elements: BTreeMap<String, Expr>,
    scope_vars: &mut HashSet<String>,
) -> Vec<Stmt> {
    let Some(left) = node.child_by_field_name("left") else {
        return vec![];
    };
    let values = node
        .child_by_field_name("right")
        .filter(|_| left.kind() == "identifier")
        .and_then(|iterable| texts(iterable, source));
    let mut targets = Vec::new();
    for name in bound_names(left, true, source) {
        let value = elements.remove(&name).or_else(|| values.clone());
        targets.push(bind(name, value.unwrap_or_default(), scope_vars));
    }
    for (part, value) in elements {
        targets.push(bind(element_name(&part), value.clone(), scope_vars));
        targets.push(bind(part, value, scope_vars));
    }
    targets
}

/// The targets of the comprehension `node` that go over known texts.
pub(super) fn comprehension_targets(node: Node, source: &str, vars: &HashSet<String>) -> Vec<Stmt> {
    let clauses = named_operands(node).into_iter();
    let clauses = clauses.filter(|clause| clause.kind() == "for_in_clause");
    clauses
        .map(|clause| (clause, loop_elements::values(clause, source, vars)))
        .flat_map(|(clause, known)| loop_targets(clause, source, known, &mut HashSet::new()))
        .filter(|target| matches!(target, Stmt::Declaration { value, .. } if *value != Expr::Empty))
        .collect()
}

/// The elements of a list, set or tuple, also of one with a name; only string literals have a
/// value.
fn texts(node: Node, source: &str) -> Option<Expr> {
    let is_named = node.kind() == "identifier";
    let node = match is_named {
        true => assigned(node, source)?,
        false => node,
    };
    if !matches!(node.kind(), "list" | "set" | "tuple" | "expression_list") {
        return None;
    }
    let elements = named_operands(node);
    if is_named && !elements.iter().all(is_text) {
        return None;
    }
    let vals = elements
        .into_iter()
        .map(|element| match is_text(&element) {
            true => parse_expr(element, source).unwrap_or_default(),
            false => Expr::Empty,
        })
        .collect();
    Some(Expr::Joined { vals })
}

pub(super) fn is_text(element: &Node) -> bool {
    matches!(element.kind(), "string" | "concatenated_string")
}

/// The only value that the innermost function that binds the variable `name`, or else the module,
/// gives it. `None` if code there can change it.
pub(super) fn assigned<'t>(name: Node<'t>, source: &str) -> Option<Node<'t>> {
    only_value(name, false, source)
}

/// [`assigned`]. `of_functions`: does reading one element, which is a function, change nothing?
pub(super) fn only_value<'t>(name: Node<'t>, of_functions: bool, source: &str) -> Option<Node<'t>> {
    let is_name = |node: Node| source[node.byte_range()] == source[name.byte_range()];
    let own = node_text(name, source).ok()?;
    let around = std::iter::successors(name.parent(), Node::parent);
    let scopes = around.filter(|n| matches!(n.kind(), "function_definition" | "module"));
    for scope in scopes {
        let body = scope.child_by_field_name("body").unwrap_or(scope);
        match bindings(scope, &own, source) {
            0 => continue,
            1 if !is_changed(body, &own, of_functions, source) => {}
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

/// Does code in `scope` use a method or an element of the variable, as `NAMES.append(x)` does, or
/// set it from another function?
// ponytail: `fill(NAMES)` and `other = NAMES` are not seen; they can add values.
fn is_changed(scope: Node, own: &str, of_functions: bool, source: &str) -> bool {
    let is_name = |node: &Node| &source[node.byte_range()] == own;
    let is_view = |node: &Node| matches!(&source[node.byte_range()], "items" | "values" | "keys");
    let mut pending = vec![(scope, false)];
    while let Some((node, is_hidden)) = pending.pop() {
        let mut operands = named_operands(node);
        let changes = match node.kind() {
            "attribute" if operands.last().is_some_and(is_view) => false,
            "attribute" | "subscript" if of_functions && is_read(node, source) => false,
            "attribute" | "subscript" => !is_hidden && operands.first().is_some_and(is_name),
            "global_statement" | "nonlocal_statement" => operands.iter().any(is_name),
            _ => false,
        };
        if changes {
            return true;
        }
        let is_hidden =
            is_hidden || node.kind() == "function_definition" && bindings(node, own, source) > 0;
        operands.retain(|operand| source[operand.byte_range()].contains(own));
        pending.extend(operands.into_iter().map(|operand| (operand, is_hidden)));
    }
    false
}

/// Is `node` a method `get`, or an element that is called, passed on or given to a variable?
fn is_read(node: Node, source: &str) -> bool {
    if node.kind() == "attribute" {
        return source[node.byte_range()].ends_with(".get");
    }
    node.parent().is_some_and(|around| {
        let is = |field| around.child_by_field_name(field) == Some(node);
        around.kind() == "argument_list" || is("function") || is("right")
    })
}

/// How often the function or module `scope` binds `own`.
fn bindings(scope: Node, own: &str, source: &str) -> usize {
    let parameters = scope.child_by_field_name("parameters");
    let mut bound = parameters.map_or(vec![], |p| bound_names(p, true, source));
    let body = scope.child_by_field_name("body").unwrap_or(scope);
    bound.extend(bound_names(body, false, source));
    bound.iter().filter(|bound| *bound == own).count()
}
