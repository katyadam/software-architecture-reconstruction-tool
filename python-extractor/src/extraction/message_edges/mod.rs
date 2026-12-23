pub mod grpc;
pub mod kafka;
pub mod rabbitmq;

use tree_sitter::{Node, Parser};

/// Source form of a destination: a string literal keeps its quotes, so later
/// passes do not look it up as a name; so does an expression that `value_source`
/// reduces. Other text loses its string syntax.
/// The `r`, `b` and `u` prefixes do not change the value, `f` does.
fn clean_value(raw: &str) -> String {
    let raw = raw.trim();
    let body = raw.trim_start_matches(['r', 'b', 'u', 'R', 'B', 'U']);
    statix::strings::literal_source(body)
        .or_else(|| value_source(raw).map(|_| raw.to_string()))
        .unwrap_or_else(|| statix::strings::clean_python_string(raw))
}

/// The part of an expression that gives its value: the content of parentheses, the
/// fallback of a conditional, a prefixed literal without its prefix. `None` if that is
/// the whole expression.
pub fn value_source(expression: &str) -> Option<String> {
    // Parentheses allow line breaks, as in the call the text comes from.
    let code = format!("({expression})");
    let mut parser = Parser::new();
    parser.set_language(&statix::python::ts_language()).ok()?;
    let tree = parser.parse(&code, None)?;
    let root = tree.root_node();
    if root.has_error() || root.named_child_count() != 1 {
        return None;
    }
    let own = root.named_child(0)?.named_child(0)?;
    let whole = last_part(own).filter(|_| own.kind() == "parenthesized_expression")?;
    let mut node = whole;
    while matches!(
        node.kind(),
        "parenthesized_expression" | "conditional_expression"
    ) {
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
    node.named_children(&mut node.walk())
        .filter(|part| part.kind() != "comment")
        .last()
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
            "a.b(c)",
            "*topics",
            "a, b",
            "",
        ] {
            assert_eq!(value_source(expression), None, "{expression}");
        }
    }
}
