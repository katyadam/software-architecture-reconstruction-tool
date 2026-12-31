//! The value that an assignment leaves in a variable which already had one: `url += "/items"`.

use statix::strings::{UNKNOWN_END, is_number, joined_text, unquote};
use tree_sitter::Node;

use super::paths::Path;
use crate::extraction::{
    ir::references_binding,
    shared::{is_addition, node_text, operands},
    source_form::{assigned_value, literal_content, source_form},
};

/// The value of `name` in `path` after `node` assigns it `value`; `None` if it keeps the old one.
/// `is_repeated`: a loop runs `node` again with the value of the run before.
pub(super) fn value_after(
    path: &Path,
    (node, value): (Node, Node),
    (name, code): (&str, &str),
    is_repeated: bool,
) -> Option<String> {
    let given = assigned_value(value, code, &path.scope);
    let old = path.scope.get(name).map_or(name, String::as_str);
    let text = match operator(node, code) {
        "+=" if [old, &given].into_iter().any(is_number) => return Some(name.to_string()),
        "+=" => appended(old, &given),
        "=" if !references_binding(value, code, name) => return Some(given),
        "=" if extends(value, code, name) => given,
        "=" => return None,
        _ => return Some(name.to_string()),
    };
    if !is_repeated {
        return Some(text);
    }
    let (old, text) = (literal_content(old), literal_content(&text));
    match text.starts_with(old) {
        _ if old.ends_with(UNKNOWN_END) => None,
        true => Some(format!("{text}{UNKNOWN_END}")),
        false => Some(name.to_string()),
    }
}

/// `+=` of `url += "/items"`; `=` also stands for a declaration.
pub(in crate::extraction) fn operator<'c>(node: Node, code: &'c str) -> &'c str {
    let operator = node.child_by_field_name("operator");
    operator.map_or("=", |operator| node_text(operator, code))
}

/// `old` and `given`, values in source form, as one text.
fn appended(old: &str, given: &str) -> String {
    let is_literal = |text: &str| text.is_empty() || unquote(text).is_some();
    let text = joined_text(literal_content(old), literal_content(given));
    source_form(&text, is_literal(old) && is_literal(given))
}

/// Is `value` a text whose parts are `name` itself or do not read it? Not `trim(name) + "/items"`.
fn extends(value: Node, code: &str, name: &str) -> bool {
    let all = |node| operands(node).into_iter().all(|n| extends(n, code, name));
    let function = value.child_by_field_name("function");
    match value.kind() {
        "int_literal" => false,
        "binary_expression" => is_addition(value, code) && all(value),
        "parenthesized_expression" | "argument_list" => all(value),
        "call_expression" if function.is_some_and(|f| node_text(f, code) == "fmt.Sprintf") => {
            value.child_by_field_name("arguments").is_some_and(all)
        }
        _ => node_text(value, code) == name || !references_binding(value, code, name),
    }
}

#[cfg(test)]
mod tests {
    use crate::extraction::block_scopes::tests::targets;

    /// The target of `http.Get(url)` after `body`; the latest first if there are more.
    fn after(body: &str) -> String {
        targets(&[&format!("func f(id string) {{ {body}; http.Get(url) }}")]).join(" ")
    }

    #[test]
    fn an_append_keeps_the_text_before_it() {
        for append in [
            "url += \"/b\"",
            "url = url + \"/b\"",
            "url = fmt.Sprintf(\"%s/b\", url)",
        ] {
            assert_eq!(after(&format!("url := \"A\"; {append}")), "A/b", "{append}");
            assert_eq!(
                after(&format!("var url string; url = id; {append}")),
                "id/b"
            );
            let branch = format!("url := \"A\"; if id != \"\" {{ {append} }}");
            assert_eq!(after(&branch), "A/b A", "{append}");
            let open = format!("url := id; if id != \"\" {{ {append} }}");
            assert_eq!(after(&open), "id/b id", "{append}");
        }
        assert_eq!(after("url := \"A\"; url = \"http://\" + url"), "http://A");
        assert_eq!(after("url := \"\"; url += \"A\""), "A");
        let block = "url := \"A\"; if id != \"\" { url := \"B\"; url += \"/b\"; g(url) }";
        assert_eq!(after(block), "A");
        assert_eq!(
            after("url := \"A\"; if ok { url := url + \"/b\"; g(url) }"),
            "A"
        );
    }

    #[test]
    fn other_changes_are_no_append() {
        assert_eq!(after("url := \"A\"; url = trim(url) + \"/b\""), "A");
        assert_eq!(after("url := \"A\"; url = trim(url)"), "A");
        for change in ["url += 1", "url -= 1", "url *= 2"] {
            assert_eq!(after(&format!("url := 5; {change}")), "url", "{change}");
        }
    }

    #[test]
    fn a_loop_appends_an_unknown_rest() {
        let in_loop = |body: &str| after(&format!("url := \"a\"; for range id {{ {body} }}"));
        assert_eq!(in_loop("url += \"/b\""), "a/b{unknown()} a");
        assert_eq!(in_loop("url += url"), "aa{unknown()} a");
        assert_eq!(in_loop("url = \"/b\" + url"), "a");
        let own = "for range id { url := \"a\"; url += \"/b\"; http.Get(url) }";
        assert_eq!(
            targets(&[&format!("func f(id string) {{ {own} }}")]),
            ["a/b"]
        );
    }
}
