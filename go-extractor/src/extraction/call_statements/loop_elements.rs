//! The values of the variable in a loop over a list of urls or paths.

use std::collections::HashMap;

use statix::{strings::normalize_whitespace, util::node_text_without_comments};
use tree_sitter::Node;

use crate::extraction::{
    message_edge_project::values::composite_items,
    shared::operands,
    source_form::{bound_source, evaluate_to_source, literal_content},
};

/// `u` of `for _, u := range urls`, and of `for u := range urls`.
pub(in crate::extraction) fn range_variable(node: Node<'_>) -> Option<Node<'_>> {
    let names = operands(node.child_by_field_name("left")?);
    names.into_iter().rfind(|name| name.kind() == "identifier")
}

/// The value of each element for `name`, the variable of the loop `node`, in source form; one that
/// is not known is the name. `None` if no element is a url or a path.
pub(in crate::extraction) fn elements(
    node: Node,
    code: &str,
    name: &str,
    scope: &HashMap<String, String>,
) -> Option<Vec<String>> {
    let list = node.child_by_field_name("right")?;
    let list = normalize_whitespace(&node_text_without_comments(list, code));
    let list = bound_source(&list, scope);
    if !list.starts_with('[') {
        return None;
    }
    let items = composite_items(&list).into_iter();
    let mut values: Vec<_> = items.map(|item| evaluate_to_source(&item, scope)).collect();
    if !values.iter().any(|value| is_url(value)) {
        return None;
    }
    let is_index = operands(node.child_by_field_name("left")?).len() == 1;
    for value in &mut values {
        if is_index || !is_url(value) {
            *value = name.to_string();
        }
    }
    Some(values)
}

fn is_url(value: &str) -> bool {
    let text = literal_content(value);
    (text.contains("://") || text.starts_with('/')) && !text.contains(['"', '`'])
}

#[cfg(test)]
mod tests {
    use crate::extraction::block_scopes::tests::targets;

    /// The targets of `http.Get(u)` in a loop over `list`, after `before`.
    fn each(before: &str, list: &str) -> String {
        let get = format!("for _, u := range {list} {{ http.Get(u + \"/c\") }}");
        let mut found = targets(&[&format!("func f(id string) {{ {before}\n{get} }}")]);
        found.sort();
        found.join(" ")
    }

    #[test]
    fn one_request_for_each_element() {
        assert_eq!(
            each("", "[]string{\"/a?x=1,2\", \"/b\"}"),
            "/a?x=1,2/c /b/c"
        );
        assert_eq!(each("", "[...]string{\"/a\", \"/b\",}"), "/a/c /b/c");
        assert_eq!(each("l := []string{\"/a\", \"/b\"}", "l"), "/a/c /b/c");
        assert_eq!(
            each("b := \"/a\"", "[]string{b + \"/x\", id}"),
            "/a/x/c u/c"
        );
        let quoted = "[]string{\"/a?q=\\\"x\", \"/b\"}";
        assert_eq!(each("", quoted), "/b/c u/c");
        let appended = "l := []string{\"/a\"}; l = append(l, id)";
        assert_eq!(each(appended, "l"), "/a/c");
        let many = vec!["\"/a\""; 33].join(", ");
        assert_eq!(each("", &format!("[]string{{{many}}}")), "u/c");
    }

    #[test]
    fn unsure_elements_are_unknown() {
        assert_eq!(each("l := []string{\"/a\"}; l[0] = id", "l"), "l/c");
        let index = "func f() { l := []string{\"/a\"}; for i := range l { http.Get(i) } }";
        assert_eq!(targets(&[index]), ["i"]);
        let behind = "u := \"/z\"; for _, u := range []string{\"/a\"} { g(u) }; http.Get(u)";
        assert_eq!(targets(&[&format!("func f() {{ {behind} }}")]), ["/z"]);
    }
}
