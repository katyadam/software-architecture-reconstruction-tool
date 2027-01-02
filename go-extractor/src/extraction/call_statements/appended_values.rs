//! The value that an assignment leaves in a variable which already had one: `url += "/items"`.

use std::iter::successors;

use statix::strings::{UNKNOWN_END, is_number, joined_text, unquote};
use tree_sitter::Node;

use super::paths::Path;
use crate::extraction::{
    block_scopes::assigned_pairs,
    open_texts::{has_open_parts, open},
    shared::{is_addition, node_text, operands},
    source_form::{assigned_value, literal_content, references_binding, source_form},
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
    let operator = operator(node, code);
    if operator == "=" && !references_binding(value, code, name) {
        return Some(given);
    }
    let old = path.scope.get(name).map_or(name, String::as_str);
    let is_unset = old == name && path.scope.contains_key(&unset(name));
    let old = match old {
        _ if is_unset => "",
        // The variable of a loop has the source of the list or map.
        _ if old.starts_with('[') || old.starts_with("map[") => name,
        _ => old,
    };
    let is_open = has_open_parts(&path.scope);
    let known = |value: String| match is_open && !value.is_empty() && unquote(&value).is_none() {
        true => source_form(&open(&value), true),
        false => value,
    };
    let text = match operator {
        _ if (operator != "=" || value.kind() == "binary_expression")
            && [old, &given].into_iter().any(is_number) =>
        {
            return Some(name.to_string());
        }
        "+=" => appended(&known(old.to_string()), &known(given)),
        "=" if extends(value, code, name) && !is_guarded(old, &given) => given,
        // The code can have changed what is known.
        "=" => return is_open.then(|| changed(name)),
        _ => return Some(name.to_string()),
    };
    if !is_repeated || is_reset(node, name, code) {
        return Some(text);
    }
    let (old, text) = (literal_content(old), literal_content(&text));
    match text.starts_with(old) {
        _ if old.ends_with(UNKNOWN_END) => None,
        true => Some(source_form(&format!("{text}{UNKNOWN_END}"), is_open)),
        false => Some(name.to_string()),
    }
}

/// `url = "http://" + url` where `url` can have a scheme: the code before it asks for that.
fn is_guarded(old: &str, given: &str) -> bool {
    let start = literal_content(given).strip_suffix(literal_content(old));
    let has = |start| unquote(old).is_none_or(|old| old.contains("://") || old.starts_with(start));
    !old.is_empty() && start.is_some_and(|start| !start.is_empty() && has(start))
}

/// Does each run of the loop around `node` give `name` a new value before it?
fn is_reset(node: Node, name: &str, code: &str) -> bool {
    let sets = |statement: Node| {
        statement.kind() == "assignment_statement"
            && operator(statement, code) == "="
            && assigned_pairs(statement, code)
                .into_iter()
                .any(|(own, value)| own == name && !references_binding(value, code, name))
    };
    let around = successors(Some(node), Node::parent).take_while(|n| n.kind() != "for_statement");
    around
        .filter_map(|n| Some((n, n.parent()?)))
        .any(|(inner, block)| {
            let mut cursor = block.walk();
            let mut statements = block.named_children(&mut cursor);
            statements
                .any(|statement| statement.end_byte() <= inner.start_byte() && sets(statement))
        })
}

/// The source of a value of which nothing is known. Not `name`, which stands for no value yet.
fn changed(name: &str) -> String {
    format!("{name}()")
}

/// What was known in part of `names` can have changed, as by `rewrite(&key)`.
pub(super) fn forget(paths: &mut [Path], names: impl IntoIterator<Item = String>) {
    for name in names {
        let open = paths.iter_mut().filter(|p| has_open_parts(&p.scope));
        for path in open {
            path.scope.insert(name.clone(), changed(&name));
            // `cfg.Prefix` of `cfg`
            let is_of = |key: &str| key.strip_prefix(&name).is_some_and(|k| k.starts_with('.'));
            let fields = path.scope.iter_mut().filter(|(key, _)| is_of(key));
            fields.for_each(|(key, value)| *value = changed(key));
        }
    }
}

/// Stands in a scope if `name` was declared without a value, `var url string`: an append starts it.
pub(super) fn unset(name: &str) -> String {
    format!("var {name}")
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

    #[test]
    fn a_variable_without_a_value_starts_empty() {
        let set = "var url string; url += \"http://a\"; url += \"/b\"";
        assert_eq!(after(set), "http://a/b");
        assert_eq!(
            after("var url string; for range id { url += \"/b\" }"),
            "/b{unknown()}"
        );
    }

    #[test]
    fn a_value_of_the_same_run_is_no_append_of_the_loop() {
        let run = "url = \"/a\"; url += \"/b\"; url += \"/c\"; http.Get(url)";
        let function = format!("func f(id string) {{ var url string; for range id {{ {run} }} }}");
        assert_eq!(targets(&[&function]), ["/a/b/c"]);
        let inner = "for range id { url := url + \"/b\"; http.Get(url) }";
        assert_eq!(
            targets(&[&format!("func f(id string) {{ url := \"/a\"; {inner} }}")]),
            ["/a/b"]
        );
    }

    #[test]
    fn numbers_and_other_names_are_no_text() {
        assert_eq!(after("url := 8000; n := 1; url = url + n"), "url");
        let list = "for _, u := range []string{\"/a\", \"/b\"} { u += \"/c\"; http.Get(u) }";
        assert_eq!(
            targets(&[&format!("func f() {{ {list} }}")]),
            ["/b/c", "/a/c"]
        );
        assert_eq!(
            after("url := id; if id == \"\" { url = idle.URL }"),
            "idle.URL"
        );
    }

    #[test]
    fn a_guarded_start_is_not_doubled() {
        for (old, start) in [
            ("\"http://a\"", "http://"),
            ("\"/a\"", "/"),
            ("id", "http://"),
        ] {
            let guard = format!("url := {old}; if ok {{ url = \"{start}\" + url }}");
            assert_eq!(after(&guard), old.trim_matches('"'), "{guard}");
        }
    }

    #[test]
    fn copies_and_resets() {
        assert_eq!(
            after("n := 80; url := n; { url := url; http.Get(url) }"),
            "80 80"
        );
        let run = "url = b; if ok { url += \"/b\"; url += \"/c\"; http.Get(url) }";
        let function = format!("func f() {{ b := \"/a\"; url := b; for range id {{ {run} }} }}");
        assert_eq!(targets(&[&function]), ["/a/b/c"]);
        let map = "for _, u := range map[string]string{\"a\": \"/a\"} { u += \"/c\"; http.Get(u) }";
        assert_eq!(targets(&[&format!("func f() {{ {map} }}")]), ["/a/c"]);
    }
}
