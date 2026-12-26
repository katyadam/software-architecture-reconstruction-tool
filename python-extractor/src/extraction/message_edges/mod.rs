pub mod expressions;
pub mod grpc;
mod grpc_modules;
pub mod kafka;
pub mod rabbitmq;

use expressions::{has_operands, parse};
use statix::{
    python::env_lookup::env_lookup_in,
    util::{named_operands, node_field_text},
};
use tree_sitter::Node;

/// Source form of a destination: a string literal keeps its quotes, so later
/// passes do not look it up as a name; so does an expression with several values, one that
/// `value_source` reduces, and a lookup or call. Other text loses its string syntax.
/// The `r`, `b` and `u` prefixes do not change the value, `f` does.
fn clean_value(raw: &str) -> String {
    let raw = raw.trim();
    let body = raw.trim_start_matches(['r', 'b', 'u', 'R', 'B', 'U']);
    statix::strings::literal_source(body)
        .or_else(|| {
            let is_kept = is_call(raw) || has_operands(raw) || value_source(raw).is_some();
            is_kept.then(|| raw.to_string())
        })
        .unwrap_or_else(|| statix::strings::clean_python_string(raw))
}

/// `name(..)`, or an environment lookup.
fn is_call(raw: &str) -> bool {
    let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    raw.ends_with(')')
        && raw
            .split_once('(')
            .is_some_and(|(name, _)| !name.is_empty() && name.chars().all(in_name))
        || env_lookup_in(raw).is_some()
}

/// The part of an expression that gives its value: the content of parentheses, the fallback of a
/// conditional, the last side of an `and`, a prefixed literal without its prefix. `None` if that
/// is the whole expression.
pub fn value_source(expression: &str) -> Option<String> {
    source_in(expression, false)
}

/// `value_source`, also of an `or`: what counts if nothing is known about the other values.
pub fn last_source(expression: &str) -> Option<String> {
    source_in(expression, true)
}

fn source_in(expression: &str, reads_or: bool) -> Option<String> {
    let (code, tree) = parse(expression)?;
    let own = tree.root_node().named_child(0)?.named_child(0)?;
    let whole = last_part(own).filter(|_| own.kind() == "parenthesized_expression")?;
    let mut node = whole;
    let is_or = |node| node_field_text(node, "operator", &code).is_ok_and(|text| text == "or");
    while matches!(
        node.kind(),
        "parenthesized_expression" | "conditional_expression"
    ) || node.kind() == "boolean_operator" && (reads_or || !is_or(node))
    {
        node = last_part(node)?;
    }
    let text = &code[node.byte_range()];
    let is_literal = node.kind() == "string"
        && !node
            .named_children(&mut node.walk())
            .any(|part| part.kind() == "interpolation");
    let source = match is_literal {
        true => text.trim_start_matches(|c: char| c.is_ascii_alphabetic()),
        false => text,
    };
    (source.len() < whole.byte_range().len()).then(|| source.to_string())
}

fn last_part(node: Node) -> Option<Node> {
    named_operands(node).pop()
}

#[cfg(test)]
mod tests {
    use super::{clean_value, value_source};

    #[test]
    fn value_source_of_an_expression() {
        for (expression, want) in [
            (r#"None if flag else "a""#, r#""a""#),
            (r#""b" if flag else ("c" if x else 'a')"#, "'a'"),
            ("None if flag\n    else TOPIC", "TOPIC"),
            (r#"flag and x and "a""#, r#""a""#),
            (r#"None if flag == " else " else "a""#, r#""a""#),
            (r#"("a")"#, r#""a""#),
            (r#"f"a""#, r#""a""#),
        ] {
            assert_eq!(value_source(expression).as_deref(), Some(want));
            assert_eq!(clean_value(expression), expression);
        }
        for expression in [
            r#""a else b""#,
            r#"f"a{b}""#,
            "TOPIC",
            "x or TOPIC",
            "a.b(c)",
            "*topics",
            "a, b",
            "",
        ] {
            assert_eq!(value_source(expression), None, "{expression}");
        }
    }
}
