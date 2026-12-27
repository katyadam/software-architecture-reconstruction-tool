//! What the receiver of a route registration stands for.

use std::collections::HashMap;

use models::{Assignment, AssignmentKey, Scope};
use tree_sitter::Node;

use super::{ExtractParams, ROUTER_PARAMETER_TYPES, SERVE_MUX_PARAMETER_TYPES, is_router_type};
use crate::extraction::{
    block_scopes,
    package_routers::router_key,
    reverse_proxies::bindings::{Binding, binding},
    shared::{node_text, operands},
};

type Assignments = HashMap<AssignmentKey, Assignment>;

/// Value of `receiver`, a variable or field that the package declares as a router, or a group of
/// one. In `s.router`, `s` must have a type of the package, also as `s := newServer()`.
pub(super) fn declared_origin<'a>(
    receiver: Node,
    code: &str,
    assignments: &'a Assignments,
) -> Option<&'a str> {
    if receiver.kind() == "identifier" {
        return match binding(receiver, code) {
            Binding::Outer => declared(node_text(receiver, code), assignments),
            Binding::Local { value, .. } => {
                let group = value?.child_by_field_name("function")?;
                let method = node_text(group.child_by_field_name("field")?, code);
                let parent = group.child_by_field_name("operand");
                // `r := r.Group("/shop")` leads to itself.
                let is_before = |p: &Node| p.start_byte() < receiver.start_byte();
                let parent = parent.filter(|p| method == "Group" && is_before(p))?;
                declared_origin(parent, code, assignments)
            }
            _ => None,
        };
    }
    let root = receiver.child_by_field_name("operand")?;
    let origin = match (root.kind() == "identifier").then(|| binding(root, code))? {
        Binding::Receiver { datatype } | Binding::Parameter { datatype, .. } => datatype,
        Binding::Local { value, datatype } => datatype.or(value)?,
        Binding::Closure { .. } | Binding::Outer => return None,
    };
    let origin = node_text(origin, code).trim_start_matches(['*', '&']);
    let end = origin.find(|c: char| !c.is_alphanumeric() && c != '_');
    let is_foreign = end.is_some_and(|end| origin[end..].starts_with('.'));
    declared(node_text(receiver, code), assignments).filter(|_| !is_foreign)
}

/// The value that makes the router `name`; for a group, the router that it is made from.
fn declared<'a>(name: &str, assignments: &'a Assignments) -> Option<&'a str> {
    let value = |name: &str| {
        let key = AssignmentKey {
            scope: Scope::Global,
            variable_name: router_key(name),
        };
        assignments.get(&key).map(|a| a.value.as_str())
    };
    let next = |router: &&'a str| value(router.split_once(".Group(")?.0);
    // Broken code can have groups in a circle.
    let mut routers = std::iter::successors(value(name), next).take(8);
    routers.find(|router| !router.contains(".Group("))
}

/// Whether a block gives the name `receiver` to something that is no router: a loop, a case, or
/// a variable with a struct. `r := r.With(auth)` still is one.
pub(super) fn is_hidden(receiver: Node, params: &ExtractParams) -> bool {
    let code = params.code;
    let name = node_text(receiver, code);
    let functions = ["func_literal", "function_declaration", "method_declaration"];
    let scopes = std::iter::successors(receiver.parent(), Node::parent)
        .take_while(|n| !functions.contains(&n.kind()));
    // `case chi.Router:`
    let case = scopes.clone().find_map(|n| n.child_by_field_name("type"));
    let case = case.map_or("", |datatype| node_text(datatype, code));
    let is_router_case = is_router_type(case, params.imports, ROUTER_PARAMETER_TYPES)
        || is_router_type(case, params.imports, SERVE_MUX_PARAMETER_TYPES);
    let mut before = scopes
        .flat_map(|scope| std::iter::once(scope).chain(operands(scope).into_iter().rev()))
        .filter(|node| node.start_byte() < receiver.start_byte());
    let hidden = before.find_map(|node| {
        let mut names = block_scopes::declared(node).into_iter();
        let (_, value) = names.find(|(n, _)| node_text(*n, code) == name)?;
        let value = value.map(|v| v.child_by_field_name("operand").unwrap_or(v));
        let is_struct = value.is_some_and(|v| v.kind() == "composite_literal");
        // `for _, r := range []chi.Router{r, r.With(auth)}`
        let ranged = node.child_by_field_name("right");
        let is_router = ranged.is_some_and(|v| block_scopes::reads_outer(v, code, name))
            || node.kind() == "type_switch_statement" && is_router_case;
        Some(is_struct || node.kind() != "short_var_declaration" && !is_router)
    });
    hidden.unwrap_or(false)
}
