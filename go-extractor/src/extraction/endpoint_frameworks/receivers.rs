//! What the receiver of a route registration stands for.

use std::collections::HashMap;

use models::{Assignment, AssignmentKey, Scope};
use tree_sitter::Node;

use crate::extraction::{
    block_scopes,
    package_routers::router_key,
    reverse_proxies::bindings::{Binding, binding},
    shared::{node_text, operands},
};

type Assignments = HashMap<AssignmentKey, Assignment>;

/// Whether `receiver` can be a variable of `scope`: a name of the function hides a global one.
pub(super) fn is_seen(receiver: Node, code: &str, scope: &Scope) -> bool {
    let is_name = receiver.kind() == "identifier";
    *scope != Scope::Global || !is_name || binding(receiver, code) == Binding::Outer
}

/// Value of the variable or field `name`, `s.router`, that the package declares as a router.
pub(super) fn declared<'a>(name: &str, assignments: &'a Assignments) -> Option<&'a Assignment> {
    assignments.get(&AssignmentKey {
        scope: Scope::Global,
        variable_name: router_key(name),
    })
}

/// [`declared`] for a receiver. `s` must have a type of the package, also as `s := newServer()`.
pub(super) fn declared_origin<'a>(
    receiver: Node,
    code: &str,
    assignments: &'a Assignments,
) -> Option<&'a str> {
    let router = declared(node_text(receiver, code), assignments)?
        .value
        .as_str();
    let Some(root) = receiver.child_by_field_name("operand") else {
        return is_seen(receiver, code, &Scope::Global).then_some(router);
    };
    let origin = match (root.kind() == "identifier").then(|| binding(root, code))? {
        Binding::Receiver { datatype } | Binding::Parameter { datatype, .. } => datatype,
        Binding::Local { value, datatype } => datatype.or(value)?,
        Binding::Closure { .. } | Binding::Outer => return None,
    };
    let origin = node_text(origin, code).split(['{', '(']).next()?;
    (!origin.contains('.')).then_some(router)
}

/// Whether a block gives the name `receiver` to something that is no router: a loop, a case, or
/// a variable with a struct. `r := r.With(auth)` still is one.
pub(super) fn is_hidden(receiver: Node, code: &str) -> bool {
    let name = node_text(receiver, code);
    let functions = ["func_literal", "function_declaration", "method_declaration"];
    let scopes = std::iter::successors(receiver.parent(), Node::parent)
        .take_while(|n| !functions.contains(&n.kind()));
    let mut before = scopes
        .flat_map(|scope| std::iter::once(scope).chain(operands(scope).into_iter().rev()))
        .filter(|node| node.start_byte() < receiver.start_byte());
    let hidden = before.find_map(|node| {
        let mut names = block_scopes::declared(node).into_iter();
        let (_, value) = names.find(|(n, _)| node_text(*n, code) == name)?;
        let value = value.map(|v| v.child_by_field_name("operand").unwrap_or(v));
        let is_struct = value.is_some_and(|v| v.kind() == "composite_literal");
        Some(node.kind() != "short_var_declaration" || is_struct)
    });
    hidden.unwrap_or(false)
}
