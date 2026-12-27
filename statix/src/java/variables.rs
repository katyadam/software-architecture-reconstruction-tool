//! The types that variables are declared with.

use tree_sitter::Node;

use crate::util::{named_operands, node_field_text, node_text};

/// The type of the variable `name` as the code at `node` sees it, if a declaration gives it.
pub(super) fn declared_type(name: &str, node: Node, source: &str) -> Option<String> {
    let mut around = std::iter::successors(Some(node), Node::parent);
    around.find_map(|scope| {
        let mut parts = named_operands(scope).into_iter().chain([scope]);
        parts.find_map(|part| type_in(part, scope, name, source))
    })
}

/// The type that `part` of `scope` declares `name` with, empty if it is not written.
fn type_in(part: Node, scope: Node, name: &str, source: &str) -> Option<String> {
    let field = |node: Node, field: &str| node_field_text(node, field, source).unwrap_or_default();
    let is_named = |node: &Node| {
        field(*node, "name") == name || node_text(*node, source).is_ok_and(|text| text == name)
    };
    let names = match part.kind() {
        "local_variable_declaration" | "field_declaration" | "constant_declaration" => {
            let mut cursor = part.walk();
            part.children_by_field_name("declarator", &mut cursor)
                .collect()
        }
        "formal_parameters" | "inferred_parameters" | "resource_specification" => {
            named_operands(part)
        }
        "lambda_expression" | "enhanced_for_statement" if part == scope => {
            let parameter = part.child_by_field_name("parameters");
            vec![parameter.unwrap_or(part)]
        }
        "catch_formal_parameter" => vec![part],
        _ => vec![],
    };
    let declared = names.into_iter().find(is_named)?;
    let typed = [declared, part];
    let mut types = typed.iter().map(|node| field(*node, "type"));
    Some(types.find(|t| !t.is_empty()).unwrap_or_default())
}
