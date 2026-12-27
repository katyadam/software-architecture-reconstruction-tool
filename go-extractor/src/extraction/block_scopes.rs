//! Where the variables of a Go function are visible, and what a branch that leaves takes along.

use std::collections::HashSet;

use tree_sitter::Node;

use super::{
    shared::{first_operand, node_text, operands, walk_named},
    struct_types::assigned_names,
};

/// Calls that do not return.
const EXITS: &[&str] = &["panic", "os.Exit", "log.Fatal", "log.Fatalf", "log.Fatalln"];

/// The names that `node` itself declares, each with its value: `n, url := next()` has none for
/// `url`.
pub(super) fn declared(node: Node<'_>) -> Vec<(Node<'_>, Option<Node<'_>>)> {
    let field = |name| node.child_by_field_name(name).map_or(Vec::new(), operands);
    // The field of a `var` also holds the commas.
    let named = || {
        node.children_by_field_name("name", &mut node.walk())
            .filter(Node::is_named)
            .collect()
    };
    let function = node.parent().and_then(|list| list.parent());
    let function = function.map_or("", |function| function.kind());
    let has = |token| node.children(&mut node.walk()).any(|c| c.kind() == token);
    let (names, values) = match node.kind() {
        // Those of a function type, `send func(url string)`.
        "parameter_declaration" if function == "function_type" => return Vec::new(),
        "parameter_declaration" | "variadic_parameter_declaration" => (named(), Vec::new()),
        "var_spec" | "const_spec" => (named(), field("value")),
        "short_var_declaration" => (field("left"), field("right")),
        "type_switch_statement" => (field("alias"), Vec::new()),
        // With `=` these assign.
        "range_clause" | "receive_statement" if !has("=") => (field("left"), Vec::new()),
        _ => return Vec::new(),
    };
    let value = |(at, name)| (name, values.get(at).copied());
    names.into_iter().enumerate().map(value).collect()
}

/// Whether `node` has variables of its own.
pub(super) fn is_scope(node: Node) -> bool {
    let kind = node.kind();
    let kinds = ["block", "func_literal", "if_statement", "for_statement"];
    kinds.contains(&kind) || kind.ends_with("switch_statement") || kind.ends_with("_case")
}

/// The names that mean after `node` what they meant before it: those declared in it, and, if
/// control does not go on after it, those assigned in it.
pub(super) fn ended_names(node: Node, code: &str) -> HashSet<String> {
    if !is_scope(node) {
        return HashSet::new();
    }
    let Some(exit) = exit_of(node, code) else {
        return declared_names(node, code, |child| !is_scope(*child));
    };
    let mut names = declared_names(node, code, |_| true);
    walk_named(node, &mut |node| names.extend(assigned_names(node, code)));
    // The next run of the loop still has the values of the variables from outside.
    let mut around = std::iter::successors(node.parent(), Node::parent);
    if exit.kind() == "continue_statement"
        && let Some(of_loop) = around.find(|n| n.kind() == "for_statement")
    {
        let of_loop = declared_names(of_loop, code, |_| true);
        names.retain(|name| of_loop.contains(name));
    }
    names
}

/// The names declared in `node` and in those of the nodes below it that `enters` takes.
pub(super) fn declared_names(
    node: Node,
    code: &str,
    enters: impl Fn(&Node) -> bool,
) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut pending = vec![node];
    while let Some(node) = pending.pop() {
        let own = declared(node).into_iter();
        names.extend(own.map(|(name, _)| node_text(name, code).to_string()));
        pending.extend(operands(node).into_iter().filter(&enters));
    }
    names
}

/// The statement at the end of a branch that lets control not go on after it.
// ponytail: `break` counts as going on, and an outer variable that a function literal sets
// before a `return` in a branch keeps its old value.
fn exit_of<'t>(branch: Node<'t>, code: &str) -> Option<Node<'t>> {
    let last = |node: Node<'t>| operands(node).into_iter().next_back();
    let is_body = branch.parent()?.kind() == "func_literal";
    let list = last(branch).filter(|n| !is_body && n.kind() == "statement_list")?;
    last(list).filter(|exit| match exit.kind() {
        "return_statement" | "continue_statement" | "goto_statement" => true,
        "expression_statement" => first_operand(*exit)
            .and_then(|call| call.child_by_field_name("function"))
            .is_some_and(|function| EXITS.contains(&node_text(function, code))),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use crate::extraction::{extract_syntactic, resolve_package_constants};

    /// The arguments of the calls of `http.Get` in the first of `files`.
    fn targets(files: &[&str]) -> Vec<String> {
        let records = files.iter().enumerate().map(|(at, code)| {
            let code = format!("package main\n\n{code}\n");
            let record = extract_syntactic(&code, &format!("p/{at}.go"));
            record.expect("Go source parses").into()
        });
        let mut records: Vec<_> = records.collect();
        resolve_package_constants(&mut records);
        let calls = records[0].call_statements.iter().map(|call| &call.metadata);
        let calls = calls.filter(|call| call.function_name == "http.Get");
        calls.map(|call| call.arguments[0].value.clone()).collect()
    }

    #[test]
    fn a_name_of_the_function_hides_a_constant() {
        let load = |function: &str| targets(&[&format!("const url = \"A\"\n\n{function}")]);
        assert_eq!(load("func f(url string) { http.Get(url) }"), ["url"]);
        assert_eq!(
            load("func f() (url string) { http.Get(url); return }"),
            ["url"]
        );
        assert_eq!(load("func f() { n, url := g(); http.Get(url) }"), ["url"]);
        assert_eq!(load("func f(n int) { http.Get(url) }"), ["A"]);
        // Only in the function literal, and with the argument if it is called there.
        let literal = "func f() { g(func(url string) { http.Get(url) }); http.Get(url) }";
        assert_eq!(load(literal), ["url", "A"]);
        let called = "func f() { go func(n int, url string) { http.Get(url) }(1, \"B\") }";
        assert_eq!(load(called), ["B"]);
        let swapped = "func f() { a, b := \"A\", \"B\"; func(a, b string) { http.Get(b) }(b, a) }";
        assert_eq!(load(swapped), ["A"]);
        let variadic = "func f() { func(url ...string) { http.Get(url) }(\"B\", \"C\") }";
        assert_eq!(load(variadic), ["url"]);
        assert_eq!(load("func f(g func(url string)) { http.Get(url) }"), ["A"]);
        // The value of `:=` still has the outer one.
        assert_eq!(load("func f() { n, url := http.Get(url) }"), ["A"]);
    }

    #[test]
    fn a_changed_package_variable_has_no_value() {
        let get = "func f() { http.Get(url) }";
        let set = "func g() { url = \"B\" }";
        for declaration in ["var url = \"A\"", "var (\n\turl = \"A\"\n)"] {
            let file = format!("{declaration}\n\n{get}\n\n");
            assert_eq!(targets(&[&file]), ["A"]);
            assert_eq!(targets(&[&format!("{file}{set}")]), ["url"]);
            assert_eq!(
                targets(&[&format!("{file}func g() {{ parse(&url) }}")]),
                ["url"]
            );
            assert_eq!(targets(&[&file, set]), ["url"]);
            // Another variable of that name.
            assert_eq!(
                targets(&[&file, "func g(url string) { url = \"B\" }"]),
                ["A"]
            );
        }
        let range =
            format!("var url = \"A\"\n\n{get}\n\nfunc g() {{ for _, url = range all {{}} }}");
        assert_eq!(targets(&[&range]), ["url"]);
        let field = "var url = \"A\"\n\nfunc f() { c.url = \"B\"; url = g(); h() }\n\n";
        assert_eq!(
            targets(&[&format!("{field}func h() {{ http.Get(url) }}")]),
            ["url"]
        );
        let closure = "var x = func() { url := \"B\"; url = \"C\" }";
        assert_eq!(
            targets(&[&format!("var url = \"A\"\n\n{closure}\n\n{get}")]),
            ["A"]
        );
        // A constant that spells its own name.
        assert_eq!(
            targets(&["func f() { http.Get(URL) }", "const URL = \"URL\""]),
            ["URL"]
        );
        // Made before the change.
        let made = "var base = \"A\"\n\nvar url = base + \"/b\"\n\nfunc g() { base = \"B\" }\n\n";
        assert_eq!(targets(&[&format!("{made}{get}")]), ["A/b"]);
    }

    #[test]
    fn a_branch_that_leaves_changes_nothing_after_it() {
        let load = |body: &str| targets(&[&format!("func f() {{ {body}; http.Get(url) }}")]);
        for exit in ["return", "panic(1)", "os.Exit(1)", "log.Fatal(url)"] {
            let branch = format!("url := \"A\"; if ok {{ url = \"B\"; {exit} }}");
            assert_eq!(load(&branch), ["A"], "{exit}");
        }
        assert_eq!(load("url := \"A\"; if ok { url = \"B\" }"), ["B"]);
        assert_eq!(load("url := \"A\"; if ok { url := \"B\"; g(url) }"), ["A"]);
        assert_eq!(load("url := \"A\"; if url := \"B\"; ok { g(url) }"), ["A"]);
        assert_eq!(
            load("url := \"A\"; g(func() error { url = \"B\"; return nil })"),
            ["B"]
        );
        assert_eq!(load("url := \"A\"; url = url + \"/b\""), ["A/b"]);
        let inner = "for { url := \"A\"; if ok { url = \"B\"; continue }; http.Get(url) }";
        assert_eq!(targets(&[&format!("func f() {{ {inner} }}")]), ["A"]);
        // The next run has the new value.
        let outer = "url := \"A\"; for { if ok { url = \"B\"; continue }; http.Get(url) }";
        assert_eq!(targets(&[&format!("func f() {{ {outer} }}")]), ["B"]);
    }

    #[test]
    fn values_of_package_variables_have_calls() {
        assert_eq!(targets(&["var r, err = http.Get(\"A\")"]), ["A"]);
        let literal = "= func(url string) { http.Get(url); http.Get(\"B\") }";
        let both = format!("const url = \"A\"\n\nvar (\n\tx {literal}\n\ty {literal}\n)");
        assert_eq!(targets(&[&both]), ["url", "B", "url", "B"]);
        let record = extract_syntactic(&format!("package main\n\n{both}"), "p/0.go");
        let callables = record.expect("Go source parses").callables;
        assert_eq!(callables.len(), 2);
        assert_ne!(callables[0].metadata.hash, callables[1].metadata.hash);
    }
}
