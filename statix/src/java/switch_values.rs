//! The values of a `switch` that is used as one.

use tree_sitter::Node;

use crate::util::named_operands;

/// What the cases of the `switch` `node` give: `case 1 -> a;`, `yield a;`. A case that throws has no
/// value.
pub(super) fn switch_values(node: Node) -> Vec<Node> {
    let cases = node.child_by_field_name("body").map(named_operands);
    let mut values = Vec::new();
    for case in cases.unwrap_or_default() {
        match named_operands(case).last() {
            Some(value) if is_arrow(case) && value.kind() == "expression_statement" => {
                values.extend(named_operands(*value));
            }
            _ => collect_yields(case, &mut values),
        }
    }
    values
}

fn is_arrow(case: Node) -> bool {
    case.kind() == "switch_rule"
}

/// The values of the `yield`s in `node`. Only a `switch` in an expression has its own ones.
fn collect_yields<'t>(node: Node<'t>, values: &mut Vec<Node<'t>>) {
    for part in named_operands(node) {
        match part.kind() {
            "yield_statement" => values.extend(named_operands(part)),
            "expression_statement" => {}
            "block"
            | "catch_clause"
            | "finally_clause"
            | "switch_expression"
            | "switch_block"
            | "switch_block_statement_group"
            | "switch_rule" => collect_yields(part, values),
            kind if kind.ends_with("_statement") => collect_yields(part, values),
            _ => {}
        }
    }
}
