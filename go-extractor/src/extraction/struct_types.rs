//! Struct types and typed package variables of a Go file.

use std::collections::BTreeMap;

use models::ir::syntax::DeclaredTypes;
use tree_sitter::Node;

use super::{
    block_scopes::{declared, is_scope},
    shared::{node_text, operands, walk_named},
    uncalled_functions::uses,
    unknown_bases::url_words,
};

/// Key of the package variables: a Go type always has a name.
pub(super) const PACKAGE_VARIABLES: &str = "";

/// Struct name -> field -> source text of its type, and the same for the package
/// variables, whose type may only show in the initializer, under [`PACKAGE_VARIABLES`]. With the
/// words of URLs.
pub(super) fn declared_types(root: Node, code: &str) -> DeclaredTypes {
    let mut types = DeclaredTypes {
        url_words: url_words(root, code),
        uses: uses(root, code),
        ..DeclaredTypes::default()
    };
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
                    let members = body.map_or(Vec::new(), |body| members(body, code));
                    let name = name.map(|n| node_text(n, code).to_string());
                    types.members.extend(name.clone().zip(Some(members)));
                    let body = body.filter(|body| body.kind() == "struct_type");
                    types.mentioned.extend(name.clone());
                    if let Some((name, body)) = name.zip(body) {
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
    collect_assigned_names(root, code, &mut types);
    types
}

pub(super) fn all_assigned_names(root: Node, code: &str) -> Vec<String> {
    let mut assigned = Vec::new();
    walk_named(root, &mut |node| {
        assigned.extend(assigned_names(node, code))
    });
    assigned
}

/// Adds the assigned names, and in `reset` those that are no variable of the function around.
fn collect_assigned_names(root: Node, code: &str, types: &mut DeclaredTypes) {
    // The variables that the blocks around a node declare before it, and where each block ends.
    let mut own: Vec<&str> = Vec::new();
    let mut blocks: Vec<(usize, usize)> = Vec::new();
    walk_named(root, &mut |node| {
        while let Some((_, outer)) = blocks.pop_if(|(end, _)| *end <= node.start_byte()) {
            own.truncate(outer);
        }
        if is_scope(node) || matches!(node.kind(), "function_declaration" | "method_declaration") {
            blocks.push((node.end_byte(), own.len()));
        }
        for name in assigned_names(node, code) {
            if !own.contains(&name.as_str()) {
                types.reset.insert(name.clone());
            }
            types.assigned.insert(name);
        }
        let mut tables = tables_set_in(node, code);
        tables.retain(|name| !own.contains(name));
        types.reset.extend(tables.into_iter().map(str::to_string));
        if !blocks.is_empty() {
            let names = declared(node).into_iter();
            own.extend(names.map(|(name, _)| node_text(name, code)));
        }
    });
}

/// `urls` of `urls[0] = url`
pub(super) fn tables_set_in<'c>(node: Node, code: &'c str) -> Vec<&'c str> {
    let is_assignment = node.kind() == "assignment_statement";
    let left = node.child_by_field_name("left").filter(|_| is_assignment);
    let items = left.map_or(Vec::new(), operands).into_iter();
    let items = items.filter(|target| target.kind() == "index_expression");
    let table = |item: Node| Some(node_text(item.child_by_field_name("operand")?, code));
    items.filter_map(table).collect()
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

/// The embedded types of a struct or an interface, and the methods of the interface.
fn members(body: Node, code: &str) -> Vec<String> {
    let list = match body.kind() {
        "struct_type" => body.named_child(0),
        kind => (kind == "interface_type").then_some(body),
    };
    let members = list.map_or(Vec::new(), operands).into_iter();
    let is_field =
        |m: &Node| m.kind() == "field_declaration" && m.child_by_field_name("name").is_some();
    let members = members.filter(|member| !is_field(member));
    let members = members.map(|m| m.child_by_field_name("type").unwrap_or(m));
    members.map(|m| node_text(m, code).to_string()).collect()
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
