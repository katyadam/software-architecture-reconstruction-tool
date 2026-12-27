//! Struct types and typed package variables of a Go file.

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use models::ir::syntax::DeclaredTypes;
use tree_sitter::Node;

use super::{
    block_scopes::{declared_names, is_scope},
    shared::{node_text, operands, walk_named},
};

/// Key of the package variables: a Go type always has a name.
pub(super) const PACKAGE_VARIABLES: &str = "";

/// Struct name -> field -> source text of its type, and the same for the package
/// variables, whose type may only show in the initializer, under [`PACKAGE_VARIABLES`].
pub(super) fn declared_types(root: Node, code: &str) -> DeclaredTypes {
    let mut types = DeclaredTypes::default();
    for declaration in root.named_children(&mut root.walk()) {
        let children: Vec<Node> = declaration
            .named_children(&mut declaration.walk())
            .collect();
        // `var ( ... )` wraps its specs once more.
        let grouped = children.iter().filter(|c| c.kind() == "var_spec_list");
        let grouped =
            grouped.flat_map(|list| list.named_children(&mut list.walk()).collect::<Vec<_>>());
        if declaration.kind() == "package_clause" {
            types.package = children
                .first()
                .map_or("", |n| node_text(*n, code))
                .to_string();
        }
        for spec in children.iter().copied().chain(grouped) {
            match spec.kind() {
                "type_spec" => {
                    let name = spec.child_by_field_name("name");
                    let body = spec.child_by_field_name("type");
                    let body = body.filter(|body| body.kind() == "struct_type");
                    types
                        .mentioned
                        .extend(name.map(|n| node_text(n, code).to_string()));
                    if let Some((name, body)) = name.zip(body) {
                        let name = node_text(name, code).to_string();
                        types.constants.insert(name, fields(body, code));
                    }
                }
                "var_spec" => {
                    let variables = types.constants.entry(PACKAGE_VARIABLES.to_string());
                    variables.or_default().extend(typed_names(spec, code));
                }
                _ => {}
            }
        }
    }
    types.assigned.extend(all_assigned_names(root, code));
    types.reset.extend(assigned_package_names(root, code));
    types
}

pub(super) fn all_assigned_names(root: Node, code: &str) -> Vec<String> {
    let mut assigned = Vec::new();
    walk_named(root, &mut |node| {
        assigned.extend(assigned_names(node, code))
    });
    assigned
}

/// The assigned names that are no variable of the function that assigns them.
pub(super) fn assigned_package_names(root: Node, code: &str) -> Vec<String> {
    let mut names = Vec::new();
    let kinds = ["function_declaration", "method_declaration"];
    let assigns = |node: &Node| !all_assigned_names(*node, code).is_empty();
    let functions = operands(root).into_iter().filter(assigns);
    let mut pending: Vec<_> = functions.map(|n| (n, Rc::new(HashSet::new()))).collect();
    while let Some((node, mut own)) = pending.pop() {
        if is_scope(node) || kinds.contains(&node.kind()) {
            let mut inner = declared_names(node, code, |child| !is_scope(*child));
            inner.extend(own.iter().cloned());
            own = Rc::new(inner);
        }
        let assigned = assigned_names(node, code).into_iter();
        names.extend(assigned.filter(|name| !own.contains(name)));
        pending.extend(
            operands(node)
                .into_iter()
                .map(|child| (child, Rc::clone(&own))),
        );
    }
    names
}

/// Targets of an assignment, and what `&name` gives away to be assigned.
pub(super) fn assigned_names(node: Node, code: &str) -> Vec<String> {
    let targets = match node.kind() {
        "assignment_statement" => node.child_by_field_name("left").map(operands),
        // With `:=` these declare the names.
        "range_clause" | "receive_statement"
            if node.children(&mut node.walk()).any(|c| c.kind() == "=") =>
        {
            node.child_by_field_name("left").map(operands)
        }
        "unary_expression" if node_text(node, code).starts_with('&') => {
            node.child_by_field_name("operand").map(|n| vec![n])
        }
        _ => None,
    };
    let named = |n: &Node| matches!(n.kind(), "identifier" | "selector_expression");
    let targets = targets.unwrap_or_default().into_iter().filter(named);
    targets.map(|n| node_text(n, code).to_string()).collect()
}

fn fields(body: Node, code: &str) -> BTreeMap<String, String> {
    let Some(list) = body.named_child(0) else {
        return BTreeMap::new();
    };
    list.named_children(&mut list.walk())
        .filter(|child| child.kind() == "field_declaration")
        .flat_map(|field| typed_names(field, code))
        .collect()
}

/// The names `node` declares, each with the text of its type or else of its initializer.
fn typed_names(node: Node, code: &str) -> Vec<(String, String)> {
    let datatype = node.child_by_field_name("type");
    let Some(datatype) = datatype.or_else(|| node.child_by_field_name("value")) else {
        return Vec::new();
    };
    node.children_by_field_name("name", &mut node.walk())
        .map(|name| {
            (
                node_text(name, code).to_string(),
                node_text(datatype, code).to_string(),
            )
        })
        .collect()
}
