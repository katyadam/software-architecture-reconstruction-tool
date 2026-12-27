//! The values of a `switch` that is used as one.

use tree_sitter::Node;

use crate::util::named_operands;

/// What the `switch` `node` gives: `case 1 -> a;`, `yield a;`. A case that throws has no value.
pub(super) fn switch_values(node: Node) -> Vec<Node> {
    let mut values = Vec::new();
    for case in named_operands(node).into_iter().flat_map(named_operands) {
        match named_operands(case).last() {
            Some(value)
                if (case.kind(), value.kind()) == ("switch_rule", "expression_statement") =>
            {
                values.extend(named_operands(*value));
            }
            _ => collect_yields(case, &mut values),
        }
    }
    values
}

/// The values of the `yield`s in `node`. A `switch` in an expression has its own ones.
fn collect_yields<'t>(node: Node<'t>, values: &mut Vec<Node<'t>>) {
    for part in named_operands(node) {
        match part.kind() {
            "yield_statement" => values.extend(named_operands(part)),
            "expression_statement" | "local_variable_declaration" | "throw_statement" => {}
            kind if kind.ends_with("_expression") && kind != "switch_expression" => {}
            _ => collect_yields(part, values),
        }
    }
}
