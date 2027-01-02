//! Source form of evaluated Go values: a string literal keeps its quotes, any
//! other text is an expression. Evaluation alone stores both without quotes,
//! and then `"payment.exchange"` reads as a field of a variable `payment` (#172).

use std::{collections::HashMap, ops::Range};

use models::{Assignment, AssignmentKey, CallStatement, ParsedCallStatement, Scope};
use statix::strings::{literal_source, unquote};
use tree_sitter::Node;

use super::{
    open_texts::has_open_parts,
    rabbitmq::{declared_queue, queue_declaration},
    shared::{
        MAX_EXPANSION_DEPTH, evaluate_expression_node, evaluate_expression_text, is_addition,
        node_text, operands, package_member, parse_index_expression, resolve_scope_value,
    },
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

/// The call with its arguments in source form, and with its place.
pub(super) fn source_call(call: &ParsedCallStatement) -> CallStatement {
    let mut metadata = call.metadata.clone();
    metadata.source_span = call.call_span.clone();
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

/// Whether `node` evaluates to string literals only, given source-form bindings. With open parts
/// each sum or format is a text.
pub(super) fn is_literal_node(node: Node, code: &str, scope: &HashMap<String, String>) -> bool {
    let all_literal = |node: Node| {
        operands(node)
            .into_iter()
            .all(|child| is_literal_node(child, code, scope))
    };
    let is_text = |node| has_open_parts(scope) || all_literal(node);
    match node.kind() {
        "interpreted_string_literal" | "raw_string_literal" => true,
        "identifier" | "selector_expression" => {
            let text = node_text(node, code);
            // Not the value of another name with the same end.
            let is_own = || scope.contains_key(text) || scope.contains_key(&package_member(text));
            let value =
                || resolve_scope_value(text, scope).filter(|_| !has_open_parts(scope) || is_own());
            let is_literal = || value().is_some_and(|value| unquote(value.trim()).is_some());
            declared_queue(text, scope).map_or_else(is_literal, |(_, literal)| literal)
        }
        "parenthesized_expression" => all_literal(node),
        "binary_expression" => is_addition(node, code) && is_text(node),
        // Evaluated by `evaluate_expression_node`.
        "call_expression" => {
            let part = |name| node.child_by_field_name(name);
            part("function").is_some_and(|function| node_text(function, code) == "fmt.Sprintf")
                && part("arguments").is_some_and(is_text)
        }
        _ => false,
    }
}

/// The value that an assignment gives its variable, in source form.
pub(super) fn assigned_value(node: Node, code: &str, scope: &HashMap<String, String>) -> String {
    let value = source_form(
        &evaluate_expression_node(node, code, scope),
        is_literal_node(node, code, scope),
    );
    queue_declaration(&value, scope).unwrap_or(value)
}

/// The arguments in the text of an argument list.
pub(super) fn split_argument_text(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut quote = '\0';
    let mut start = 0usize;

    for (index, ch) in input.char_indices() {
        match ch {
            '"' | '`' => {
                if !in_string {
                    in_string = true;
                    quote = ch;
                } else if ch == quote {
                    in_string = false;
                }
            }
            '(' if !in_string => depth += 1,
            ')' if !in_string => depth -= 1,
            ',' if !in_string && depth == 0 => {
                parts.push(input[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }

    let tail = input[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

/// Evaluates like `evaluate_expression_text`, but keeps the quotes when the
/// result is a string literal. `scope` holds source-form bindings.
pub(super) fn evaluate_to_source(raw: &str, scope: &HashMap<String, String>) -> String {
    literal_source(&bound_source(raw, scope))
        .unwrap_or_else(|| evaluate_expression_text(raw, scope))
}

/// The expression that `raw` is bound to, itself not evaluated: names in it are kept.
pub(super) fn bound_source(raw: &str, scope: &HashMap<String, String>) -> String {
    let mut expr = raw.trim().trim_end_matches(',').to_string();
    for _ in 0..MAX_EXPANSION_DEPTH {
        if unquote(&expr).is_some() {
            break;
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
    expr
}

/// String literals of a Go expression, in source form. A literal inside a call or
/// an index stays a bare name to resolve: `os.Getenv("ORDERS_TOPIC")` names a
/// setting, it is not the topic itself. Calls that return their argument are
/// removed before (`wrapped_literals`).
pub(super) fn string_literals(raw: &str) -> Vec<String> {
    let mut nesting = 0usize;
    let mut end = 0;
    literal_spans(raw)
        .into_iter()
        .map(|span| {
            for byte in raw[end..span.start].bytes() {
                match byte {
                    b'(' | b'[' => nesting += 1,
                    b')' | b']' => nesting = nesting.saturating_sub(1),
                    _ => {}
                }
            }
            end = span.end;
            source_form(&raw[span.start + 1..span.end - 1], nesting == 0)
        })
        .collect()
}

/// Where the string literals of a Go expression are, quotes included.
pub(super) fn literal_spans(raw: &str) -> Vec<Range<usize>> {
    let bytes = raw.as_bytes();
    let mut spans = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let start = index;
        let delimiter = bytes[index];
        index += 1;
        if delimiter != b'"' && delimiter != b'`' {
            continue;
        }
        while index < bytes.len() {
            if delimiter == b'"' && bytes[index] == b'\\' {
                index += 2;
                continue;
            }
            index += 1;
            if bytes[index - 1] == delimiter {
                spans.push(start..index);
                break;
            }
        }
    }
    spans
}

/// Whether `value` mentions `name` as an identifier or selector, as in
/// `r.Body = wrap(r.Body)`. Text inside string literals never counts, so
/// `api := router.Group("/api")` is not self-referential.
pub(super) fn references_binding(value: Node, code: &str, name: &str) -> bool {
    if matches!(value.kind(), "identifier" | "selector_expression")
        && node_text(value, code) == name
    {
        return true;
    }
    value
        .named_children(&mut value.walk())
        .any(|child| references_binding(child, code, name))
}
