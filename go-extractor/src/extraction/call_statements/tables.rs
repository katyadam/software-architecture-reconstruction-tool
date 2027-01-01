//! Loops over lists and maps with known texts: each element gives the variables of the loop their
//! values, on a path of its own.

use std::{collections::HashMap, iter::successors};

use models::Scope;
use tree_sitter::Node;

use super::Calls;
use super::paths::{Element, MAX_ELEMENTS, Path};
use crate::extraction::{
    block_scopes::declared,
    package_constants::{is_table, is_url_table, names_in},
    parse_go_tree,
    project_types::bindings::enclosing_declaration,
    shared::{evaluate_expression_node, first_operand, node_text, operands, walk_named},
    source_form::{assigned_value, bound_source, source_bindings},
    struct_types::all_assigned_names,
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
        let (name, Some(variable)) = (node_text(list, code), variables.last()) else {
            return;
        };
        let known = |path: &Path| {
            let table = bound_source(name, &path.scope);
            if list.kind() == "composite_literal" {
                return elements(&table, &variables, &path.scope);
            }
            let copies = path.scope.values().filter(|value| **value == table);
            if !is_table(&table) || copies.count() != 1 || !is_unchanged(list, &table, code) {
                return None;
            }
            let package = source_bindings(assignments, &Scope::Global);
            if path.is_new_since(0, name) || bound_source(name, &package) != table {
                return elements(&table, &variables, &path.scope);
            }
            // Names in a list of the package are those of the package.
            is_url_table(&table).then(|| elements(&table, &variables, &package))?
        };
        let each = self.values.paths().iter().map(known).collect();
        self.declare(clause);
        for path in self.values.paths_mut() {
            let value = evaluate_expression_node(list, code, &path.scope);
            path.scope.insert(variable.to_string(), value);
        }
        self.values.split(each);
    }
}

/// Does the function around the variable `list` leave the elements of `table` as they are?
fn is_unchanged(list: Node, table: &str, code: &str) -> bool {
    let Some(function) = enclosing_declaration(list).filter(|_| list.kind() == "identifier") else {
        return false;
    };
    let (mut is_same, mut is_behind, mut others) = (true, false, Vec::new());
    walk_named(function, &mut |node| {
        let is_list = node.kind() == "identifier" && node_text(node, code) == node_text(list, code);
        is_same &= !is_list || is_read(node, code) == Some(true);
        is_behind |= is_list;
        // Another variable behind the list can have the name of one in it.
        let new = declared(node).into_iter().filter(|_| is_behind);
        others.extend(new.map(|(name, _)| node_text(name, code).to_string()));
    });
    others.extend(all_assigned_names(function, code));
    is_same && !names_in(table).any(|name| others.iter().any(|other| other == name))
}

/// Does the list `name` get a new value here, or only give one? Not `fill(urls)`, `urls[0] = url`,
/// `copy := urls` or `_, urls = load()`.
fn is_read<'t>(name: Node<'t>, code: &str) -> Option<bool> {
    let user = name.parent()?;
    let (around, left) = (user.parent()?, |n: Node<'t>| n.child_by_field_name("left"));
    Some(match user.kind() {
        "range_clause" | "var_spec" | "parameter_declaration" => true,
        "argument_list" => {
            let function = node_text(around.child_by_field_name("function")?, code);
            READERS.contains(&function.split('.').next()?)
        }
        "index_expression" => {
            around.kind() != "unary_expression" && left(around.parent()?) != Some(around)
        }
        "expression_list" if left(around) == Some(user) => {
            operands(around.child_by_field_name("right")?).len() == operands(user).len()
        }
        "expression_list" => around.kind() == "return_statement",
        _ => false,
    })
}

/// The elements of `table`, the source of a list or map, for `variables`; `None` if they are too
/// many or none has a text.
fn elements(
    table: &str,
    variables: &[&str],
    scope: &HashMap<String, String>,
) -> Option<Vec<Element>> {
    is_table(table).then_some(())?;
    let code = format!("package p\nvar x = {table}");
    let tree = parse_go_tree(&code).ok()?;
    let root = Some(tree.root_node()).filter(|root| !root.has_error());
    let mut nodes = successors(root, |node| operands(*node).pop());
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
        let key = key.and_then(text).map(|k| (variables[0].to_string(), k));
        let value = variables.get(1).map(|name| (name.to_string(), value));
        Some(key.into_iter().chain(value).collect())
    };
    let found: Vec<Element> = items.into_iter().map(element).collect::<Option<_>>()?;
    let mut values = found.iter().flatten().map(|(_, value)| value);
    let is_known = |value: &String| value.starts_with(['"', '`']) || value.contains("://");
    values.any(is_known).then_some(found)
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
        let is_raw = |target: &str| target.starts_with("[]string{") || target == "l/c";
        for change in [
            "l[0] = id",
            "l = l[1:]",
            "l = filter(l)",
            "_, l = load()",
            "l = append(l[:0], l[1:]...)",
            "if ok { l[0] = id }",
            "if ok { fill(l) }",
            "m := l; m[0] = id",
            "fill(l)",
            "fill(&l)",
            "fill(l...)",
            "fill(l[:1])",
        ] {
            assert!(is_raw(&each(&format!("{LIST}; {change}"), "l")), "{change}");
        }
        for same in ["l = append(l, id)", "fmt.Println(l, len(l))", "check(l[0])"] {
            assert_eq!(each(&format!("{LIST}; {same}"), "l"), "/a/c /b/c", "{same}");
        }
        // `b` is another one in the loop.
        let base = "b := \"/a\"; l := []string{b + \"/x\"}";
        assert_eq!(each(base, "l"), "/a/x/c");
        for change in ["b = \"/z\"", "b, c := \"/z\", 1", "if ok { b = \"/z\" }"] {
            assert!(is_raw(&each(&format!("{base}; {change}"), "l")), "{change}");
        }
        let field = "c.b = \"/a\"; l := []string{c.b + \"/x\"}; c.b = \"/z\"";
        assert_ne!(each(field, "l"), "/z/x/c");
        // The variable of the loop is another one.
        let own = "u := \"/z\"; for _, u := range []string{u + \"/a\"} { http.Get(u) }";
        assert_eq!(with("", own), "/z/a");
        let parts = "[]string{\"http://a/\" + id, \"http://b/\" + id}";
        assert_eq!(each("", parts), "http://a/id/c http://b/id/c");
    }

    #[test]
    fn functions_in_a_loop() {
        for call in [
            "func(u string) { http.Get(u) }(u)",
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
        assert_eq!(
            run("p := \"/a\"; if ok { p = \"/b\" }; http.Get(u + p)"),
            64
        );
        let behind = "x := \"/z\"; for _, u := range []string{\"/a\", \"/b\"} { if id == u { x = u } }; http.Get(x)";
        assert_eq!(with("", behind), "/a /b /z");
    }

    #[test]
    fn paths_before_the_loop_do_not_count() {
        let six = |start: &str| {
            let urls: Vec<_> = (0..6).map(|i| format!("\"/{start}{i}\"")).collect();
            format!(
                "for _, u := range []string{{{}}} {{ http.Get(u) }}",
                urls.join(", ")
            )
        };
        let two = with("", &format!("{}; {}", six("a"), six("b")));
        assert_eq!(two.split(' ').count(), 12, "{two}");
        let ifs = "a, b, c := \"1\", \"1\", \"1\"; if x { a = \"2\" }; if y { b = \"2\" }; if z { c = \"2\" }";
        let behind = with("", &format!("{ifs}; {}", six("a")));
        assert_eq!(behind.split(' ').count(), 6, "{behind}");
        // Each list can be the one of the loop.
        let other = format!("{LIST}; if id != \"\" {{ l = []string{{\"/z\"}} }}");
        assert_eq!(each(&other, "l"), "/a/c /b/c /z/c");
        let unknown = format!("{LIST}; if id != \"\" {{ l = load() }}");
        assert_eq!(each(&unknown, "l"), "/a/c /b/c load()/c");
    }

    #[test]
    fn a_variable_from_outside_keeps_its_element() {
        let run = "u := \"/z\"; for _, u = range []string{\"/a\", \"/b\"} { if id == u { break } }; http.Get(u)";
        // The list is not empty: `/z` does not get there.
        assert_eq!(with("", run), "/a /b");
    }
}
