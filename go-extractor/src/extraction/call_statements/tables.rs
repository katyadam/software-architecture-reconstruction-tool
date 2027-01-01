//! Lists and maps with known texts: in a loop each element gives the variables their values, on a
//! path of its own. Code that changes the elements makes them unknown.

use std::{collections::HashMap, iter::successors};

use models::Scope;
use tree_sitter::Node;

use super::Calls;
use super::paths::{Element, MAX_ELEMENTS};
use crate::extraction::{
    package_constants::{is_table, is_url_table},
    parse_go_tree,
    shared::{evaluate_expression_node, first_operand, node_text, operands},
    source_form::{assigned_value, bound_source, references_binding, source_bindings},
    struct_types::tables_set_in,
};

/// Functions, and packages of them, that leave the elements of a list as they are or sort them.
const READERS: &[&str] = &["append", "cap", "fmt", "len", "log", "sort", "strings"];

impl Calls<'_> {
    /// Gives the variables of the loop with `clause`, `for i, u := range urls`, their values.
    pub(super) fn range(&mut self, clause: Node) {
        let (code, assignments) = (self.code, self.assignments);
        let part = |name| clause.child_by_field_name(name);
        let (Some(list), Some(left)) = (part("right"), part("left")) else {
            return;
        };
        let variables: Vec<_> = operands(left).iter().map(|n| node_text(*n, code)).collect();
        let name = node_text(list, code);
        let is_split = self.values.split(|path| {
            let table = bound_source(name, &path.scope);
            if list.kind() != "identifier" || path.is_new_since(0, name) {
                return elements(&table, name, &variables, &path.scope);
            }
            // Names in a list of the package are those of the package.
            let scope = || source_bindings(assignments, &Scope::Global);
            is_url_table(&table).then(|| elements(&table, name, &variables, &scope()))?
        });
        if let Some(variable) = variables.last().filter(|_| !is_split) {
            for path in self.values.paths_mut() {
                let value = evaluate_expression_node(list, code, &path.scope);
                path.scope.insert(variable.to_string(), value);
            }
        }
    }

    /// `urls[0] = url` and `urls = other(urls)`; an append keeps the elements before it.
    pub(super) fn forget_changed(&mut self, statement: Node, pairs: &[(String, Node)]) {
        let code = self.code;
        let is_other = |(name, value): &&(String, Node)| {
            let is_append = node_text(*value, code).starts_with("append(");
            !is_append && references_binding(*value, code, name)
        };
        let changed = pairs.iter().filter(is_other).map(|(name, _)| name.as_str());
        for name in changed.chain(tables_set_in(statement, code)) {
            self.forget_table(name);
        }
    }

    /// `fill(urls)`, `fill(&urls)` and `fill(urls[1:])`
    pub(super) fn forget_passed(&mut self, function: Node, arguments: Option<Node>) {
        let start = node_text(function, self.code).split('.').next();
        let arguments = arguments.filter(|_| start.is_some_and(|start| !READERS.contains(&start)));
        let arguments = arguments.map_or(Vec::new(), operands).into_iter();
        for argument in arguments.filter(|argument| argument.kind() != "index_expression") {
            let text = node_text(argument, self.code).trim_start_matches('&');
            self.forget_table(text.split('[').next().unwrap_or(text));
        }
    }

    fn forget_table(&mut self, name: &str) {
        for path in self.values.paths_mut() {
            if path.scope.get(name).is_some_and(|value| is_table(value)) {
                let item = format!("{name}[");
                path.scope.retain(|name, _| !name.starts_with(&item));
                path.scope.insert(name.to_string(), name.to_string());
            }
        }
    }
}

/// The elements of `table`, the source of the list or map `name`; `None` if they are too many or
/// none has a text.
fn elements(
    table: &str,
    name: &str,
    variables: &[&str],
    scope: &HashMap<String, String>,
) -> Option<Vec<Element>> {
    is_table(table).then_some(())?;
    let code = format!("package p\nvar x = {table}");
    let tree = parse_go_tree(&code).ok()?;
    let mut nodes = successors(Some(tree.root_node()), |node| operands(*node).pop());
    let literal = nodes.find(|node| node.kind() == "composite_literal")?;
    let items = operands(literal.child_by_field_name("body")?);
    if items.is_empty() || items.len() > MAX_ELEMENTS {
        return None;
    }
    let text = |node: Node| Some(assigned_value(first_operand(node)?, &code, scope));
    let element = |item: Node| {
        let part = |name| item.child_by_field_name(name);
        let value = text(part("value").unwrap_or(item))?;
        let key = part("key").filter(|_| table.starts_with("map["));
        let key = key.and_then(text);
        let first = variables.first()?;
        let mut element = vec![(format!("{name}[{first}]"), value.clone())];
        element.extend(key.map(|key| (first.to_string(), key)));
        element.extend(variables.get(1).map(|name| (name.to_string(), value)));
        Some(element)
    };
    let found: Vec<Element> = items.into_iter().map(element).collect::<Option<_>>()?;
    let mut values = found.iter().flatten().map(|(_, value)| value);
    values
        .any(|value| value.starts_with(['"', '`']))
        .then_some(found)
}

#[cfg(test)]
mod tests {
    use crate::extraction::block_scopes::tests::targets;

    /// The sorted targets of `http.Get` in `body`, in a file with `package`.
    fn with(package: &str, body: &str) -> String {
        let mut found = targets(&[&format!("{package}\n\nfunc f(id string) {{ {body} }}")]);
        found.sort();
        found.join(" ")
    }

    /// The targets in a loop over `list` after `before`.
    fn each(before: &str, list: &str) -> String {
        let run = format!("{before}\nfor _, u := range {list} {{ http.Get(u + \"/c\") }}");
        with("", &run)
    }

    const LIST: &str = "l := []string{\"/a\", \"/b\"}";

    #[test]
    fn one_request_for_each_element() {
        assert_eq!(
            each("", "[]string{\"/a?x=1,2\", \"/b\"}"),
            "/a?x=1,2/c /b/c"
        );
        assert_eq!(
            each("", "[...]string{\n\"/a\", // {\n\"/b\",\n}"),
            "/a/c /b/c"
        );
        assert_eq!(each(LIST, "l"), "/a/c /b/c");
        assert_eq!(
            each("b := \"/a\"", "[]string{b + \"/x\", id}"),
            "/a/x/c id/c"
        );
        assert_eq!(each("", "map[string]string{\"k\": \"/a\"}"), "/a/c");
        let keys = "for k := range map[string]int{\"/a\": 1} { http.Get(k) }";
        assert_eq!(with("", keys), "/a");
        let index =
            format!("{LIST}; for i := range l {{ u := l[i]; http.Get(u); http.Get(l[i]) }}");
        assert_eq!(with("", &index), "/a /a /b /b");
        // The variable ends with the loop.
        let behind = "u := \"/z\"; for _, u := range []string{\"/a\"} { g(u) }; http.Get(u)";
        assert_eq!(with("", behind), "/z");
    }

    #[test]
    fn a_list_of_the_package() {
        let run = "b := \"/z\"; for _, u := range l { http.Get(u) }";
        let list = "const b = \"/a\"\n\nvar l = []string{b + \"/x\", \"/b\"}";
        assert_eq!(with(list, run), "/a/x /b");
        let function = "func f(id string) { for _, u := range l { http.Get(u) } }";
        let other = "var l = []string{\"/a\", \"/b\"}";
        let load = |change: &str| targets(&[function, &format!("{other}\n\n{change}")]);
        assert_eq!(load("").len(), 2);
        for change in ["l = load()", "l[0] = load()", "fill(&l)"] {
            assert_eq!(load(&format!("func g() {{ {change} }}")), ["l"], "{change}");
        }
        assert_eq!(load("func g(l []string) { l[0] = load() }").len(), 2);
        // `b` is a name of the other file.
        assert_eq!(
            targets(&[function, "var l = []string{b + \"/x\", \"/b\"}"]),
            ["l"]
        );
    }

    #[test]
    fn a_changed_list_is_unknown() {
        for change in [
            "l[0] = id",
            "l = l[1:]",
            "l = filter(l)",
            "fill(l)",
            "fill(&l)",
            "fill(l[:1])",
        ] {
            assert_eq!(each(&format!("{LIST}; {change}"), "l"), "l/c", "{change}");
        }
        for same in ["l = append(l, id)", "fmt.Println(l, len(l))", "check(l[0])"] {
            assert_eq!(each(&format!("{LIST}; {same}"), "l"), "/a/c /b/c", "{same}");
        }
        let run = format!("{LIST}; for i := range l {{ l[i] = id; http.Get(l[i]) }}");
        assert_eq!(with("", &run), "l[i]");
    }

    #[test]
    fn functions_in_a_loop() {
        for call in [
            "func(u string) { http.Get(u) }(u)",
            "func(n int, t string) { http.Get(t) }(1, u)",
            "func() { http.Get(u) }()",
        ] {
            let run = format!("{LIST}; for _, u := range l {{ go {call} }}");
            assert_eq!(with("", &run), "/a /b", "{call}");
        }
    }

    #[test]
    fn nested_loops_give_each_pair_once() {
        let nested = |n: usize| {
            let paths = (0..n).map(|i| format!("\"/{i}\"")).collect::<Vec<_>>();
            let inner = format!(
                "for _, p := range []string{{{}}} {{ http.Get(u + p) }}",
                paths.join(", ")
            );
            with(
                "",
                &format!(
                    "{LIST}; var e error; for _, u := range l {{ {inner}; if id != \"\" {{ e = g() }}; http.Get(u) }}"
                ),
            )
        };
        assert_eq!(nested(2), "/a /a/0 /a/1 /b /b/0 /b/1");
        assert!(!nested(17).contains("/a/0"));
    }

    #[test]
    fn each_element_counts_where_the_body_branches() {
        let urls: Vec<_> = (0..32).map(|i| format!("\"/{i:02}\"")).collect();
        let run = |body: &str| {
            let list = urls.join(", ");
            let run = format!("x := \"\"; for _, u := range []string{{{list}}} {{ {body} }}; g(x)");
            with("", &run).split(' ').count()
        };
        assert_eq!(run("if id == u { x = \"b\"; continue }; http.Get(u)"), 32);
        assert_eq!(run("http.Get(u); if id == u { x = \"b\"; break }"), 32);
        let behind = "x := \"/z\"; for _, u := range []string{\"/a\", \"/b\"} { if id == u { x = u } }; http.Get(x)";
        assert_eq!(with("", behind), "/a /b /z");
    }
}
