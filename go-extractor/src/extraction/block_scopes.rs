//! Where the variables of a Go function are visible.

use tree_sitter::Node;

use super::{
    ir::assignment_pairs,
    shared::{node_text, operands},
};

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
    let is_of_function = || {
        let function = node.parent().and_then(|list| list.parent());
        let kinds = ["function_declaration", "method_declaration", "func_literal"];
        function.is_some_and(|function| kinds.contains(&function.kind()))
    };
    let has = |token| node.children(&mut node.walk()).any(|c| c.kind() == token);
    let (names, values) = match node.kind() {
        // Not those of a type, `send func(url string)`.
        "parameter_declaration" | "variadic_parameter_declaration" if is_of_function() => {
            (named(), Vec::new())
        }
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

/// The names that `node` gives a value, each with it.
pub(super) fn assigned_pairs<'t>(node: Node<'t>, code: &'t str) -> Vec<(String, Node<'t>)> {
    if !matches!(node.kind(), "var_spec" | "const_spec") {
        return assignment_pairs(node, code);
    }
    let text = |name| node_text(name, code).to_string();
    let names = declared(node).into_iter();
    names.filter_map(|(n, v)| Some((text(n), v?))).collect()
}

/// `go func(url string) { .. }(url)`: the parameters keep the values from outside.
pub(super) fn takes_its_name(parameter: Node, code: &str) -> bool {
    let literal = parameter.parent().and_then(|list| list.parent());
    let call = literal.and_then(|literal| literal.parent());
    let arguments = call.and_then(|call| call.child_by_field_name("arguments"));
    let arguments = arguments.map_or(Vec::new(), operands);
    let is_argument = |name| {
        arguments
            .iter()
            .any(|a| node_text(*a, code) == node_text(name, code))
    };
    parameter.kind() == "parameter_declaration"
        && declared(parameter)
            .iter()
            .any(|(name, _)| is_argument(*name))
}

/// The texts that `go func(url string) { .. }(u)` gives the names of `parameter`, if any.
pub(super) fn passed_texts<'t>(parameter: Node<'t>, code: &str) -> Vec<(String, Node<'t>)> {
    let datatype = parameter.child_by_field_name("type");
    let list = parameter
        .parent()
        .filter(|_| datatype.is_some_and(|d| node_text(d, code) == "string"));
    let call = list.and_then(|list| list.parent()?.parent());
    let arguments = call.and_then(|call| call.child_by_field_name("arguments"));
    let names = list
        .map_or(Vec::new(), operands)
        .into_iter()
        .flat_map(declared)
        .map(|(name, _)| name);
    let passed = names.zip(arguments.map_or(Vec::new(), operands));
    let is_own = |name: &Node| name.parent() == Some(parameter);
    let passed = passed.filter(|(name, _)| is_own(name));
    passed
        .map(|(name, argument)| (node_text(name, code).to_string(), argument))
        .collect()
}

/// Whether `node` has variables of its own.
pub(super) fn is_scope(node: Node) -> bool {
    let kind = node.kind();
    let kinds = ["block", "func_literal", "if_statement", "for_statement"];
    kinds.contains(&kind) || kind.ends_with("switch_statement") || kind.ends_with("_case")
}

/// Whether `function` has `name` outside of the blocks that declare it.
pub(super) fn reads_outer(function: Node, code: &str, name: &str) -> bool {
    let mut pending = vec![function];
    while let Some(node) = pending.pop() {
        if node.kind() == "identifier" && node_text(node, code) == name {
            return true;
        }
        let is_block = node == function || is_scope(node);
        if !is_block || !declares(node, code, name) {
            pending.extend(operands(node));
        }
    }
    false
}

/// Whether `block` declares `name`, not only a block in it.
fn declares(block: Node, code: &str, name: &str) -> bool {
    let mut pending = vec![block];
    while let Some(node) = pending.pop() {
        if declared(node)
            .iter()
            .any(|(n, _)| node_text(*n, code) == name)
        {
            return true;
        }
        pending.extend(operands(node).into_iter().filter(|child| !is_scope(*child)));
    }
    false
}

#[cfg(test)]
pub(super) mod tests {
    use crate::extraction::{extract_syntactic, resolve_package_constants};

    /// The arguments of the calls of `http.Get` in the first of `files`.
    pub(in crate::extraction) fn targets(files: &[&str]) -> Vec<String> {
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
        // Only in the function literal.
        let literal = "func f() { g(func(url string) { http.Get(url) }); http.Get(url) }";
        assert_eq!(load(literal), ["url", "A"]);
        let block = "func f() { if ok { n, url := g(); use(url) }; http.Get(url) }";
        assert_eq!(load(block), ["A"]);
        let called = "func f() { url := \"B\"; go func(url string) { http.Get(url) }(url) }";
        assert_eq!(load(called), ["B"]);
        assert_eq!(load("func f(g func(url string)) { http.Get(url) }"), ["A"]);
        assert_eq!(
            load("func f(g interface{ G(url string) }) { http.Get(url) }"),
            ["A"]
        );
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
        let mixed = "func g() { url = \"B\"; go func(url string) {}(url) }";
        assert_eq!(
            targets(&[&format!("var url = \"A\"\n\n{get}\n\n{mixed}")]),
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
    fn a_variable_of_a_block_ends_with_it() {
        let load = |body: &str| targets(&[&format!("func f() {{ {body}; http.Get(url) }}")]);
        assert_eq!(load("url := \"A\"; if ok { url = \"B\" }"), ["B", "A"]);
        assert_eq!(load("url := \"A\"; if ok { url := \"B\"; g(url) }"), ["A"]);
        assert_eq!(load("url := \"A\"; if url := \"B\"; ok { g(url) }"), ["A"]);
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
