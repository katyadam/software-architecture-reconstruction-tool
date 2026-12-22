//! Source form of evaluated Go values: a string literal keeps its quotes, any
//! other text is an expression. Evaluation alone stores both without quotes,
//! and then `"payment.exchange"` reads as a field of a variable `payment` (#172).

use std::collections::HashMap;

use models::{Assignment, AssignmentKey, CallStatement, ParsedCallStatement, Scope};
use statix::strings::{literal_source, unquote};
use tree_sitter::Node;

use super::shared::{
    MAX_EXPANSION_DEPTH, evaluate_expression_text, node_text, parse_index_expression,
    resolve_scope_value,
};

/// Like `scope_bindings`, with values in source form: a string literal keeps
/// its quotes, so evaluation never looks its content up as a name.
pub(super) fn source_bindings(
    assignments: &HashMap<AssignmentKey, Assignment>,
    scope: &Scope,
) -> HashMap<String, String> {
    assignments
        .iter()
        .filter(|(key, _)| key.scope == *scope)
        .map(|(_, assignment)| {
            (
                assignment.variable_name.clone(),
                source_form(&assignment.value, assignment.literal),
            )
        })
        .collect()
}

/// Source-form bindings visible in `scope`: file globals and its own locals.
pub(super) fn merged_source_bindings(
    assignments: &HashMap<AssignmentKey, Assignment>,
    scope: &Scope,
) -> HashMap<String, String> {
    let mut values = source_bindings(assignments, &Scope::Global);
    values.extend(source_bindings(assignments, scope));
    values
}

/// The call with its arguments in source form.
pub(super) fn source_call(call: &ParsedCallStatement) -> CallStatement {
    let mut metadata = call.metadata.clone();
    for (argument, literal) in metadata.arguments.iter_mut().zip(&call.literal_arguments) {
        argument.value = source_form(&argument.value, *literal);
    }
    metadata
}

/// Puts the quotes back on an evaluated string literal. Raw strings still have theirs.
pub(super) fn source_form(value: &str, literal: bool) -> String {
    if !literal || value.is_empty() || unquote(value).is_some() {
        return value.to_string();
    }
    format!("\"{value}\"")
}

/// Text of a source-form value without the quotes of a literal.
pub(super) fn literal_content(source: &str) -> &str {
    unquote(source).unwrap_or(source)
}

/// Whether `node` evaluates to string literals only, given source-form bindings.
pub(super) fn is_literal_node(node: Node, code: &str, scope: &HashMap<String, String>) -> bool {
    let all_literal = |node: Node| {
        node.named_children(&mut node.walk())
            .all(|child| is_literal_node(child, code, scope))
    };
    match node.kind() {
        "interpreted_string_literal" | "raw_string_literal" => true,
        "identifier" | "selector_expression" => resolve_scope_value(node_text(node, code), scope)
            .is_some_and(|value| unquote(value.trim()).is_some()),
        "parenthesized_expression" => all_literal(node),
        "binary_expression" => {
            let operator = node.child_by_field_name("operator");
            operator.is_some_and(|operator| node_text(operator, code) == "+") && all_literal(node)
        }
        _ => false,
    }
}

/// Evaluates like `evaluate_expression_text`, but keeps the quotes when the
/// result is a string literal. `scope` holds source-form bindings.
pub(super) fn evaluate_to_source(raw: &str, scope: &HashMap<String, String>) -> String {
    let mut expr = raw.trim().trim_end_matches(',').to_string();
    for _ in 0..MAX_EXPANSION_DEPTH {
        if let Some(literal) = literal_source(&expr) {
            return literal;
        }
        let bound = resolve_scope_value(&expr, scope).or_else(|| {
            let (map_name, key) = parse_index_expression(&expr)?;
            let key = evaluate_expression_text(key, scope);
            scope.get(&format!("{map_name}[{key}]"))
        });
        match bound.map(|value| value.trim()) {
            Some(value) if value != expr => expr = value.to_string(),
            _ => break,
        }
    }
    evaluate_expression_text(raw, scope)
}

/// String literals of a Go expression, in source form. A literal inside a call or
/// an index stays a bare name to resolve: `os.Getenv("ORDERS_TOPIC")` names a
/// setting, it is not the topic itself.
pub(super) fn string_literals(raw: &str) -> Vec<String> {
    let mut values = Vec::new();
    let bytes = raw.as_bytes();
    let mut nesting = 0usize;
    let mut index = 0;
    while index < bytes.len() {
        let delimiter = bytes[index];
        index += 1;
        match delimiter {
            b'(' | b'[' => nesting += 1,
            b')' | b']' => nesting = nesting.saturating_sub(1),
            _ => {}
        }
        if delimiter != b'"' && delimiter != b'`' {
            continue;
        }
        let start = index;
        while index < bytes.len() {
            if delimiter == b'"' && bytes[index] == b'\\' {
                index += 2;
                continue;
            }
            if bytes[index] == delimiter {
                values.push(source_form(&raw[start..index], nesting == 0));
                index += 1;
                break;
            }
            index += 1;
        }
    }
    values
}
