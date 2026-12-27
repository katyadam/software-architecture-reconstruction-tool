//! The names that code uses but does not bind: a star import can give them.

use std::collections::BTreeSet;

use statix::util::named_operands;
use tree_sitter::Node;

use crate::extraction::module::has_star;

type Names<'c> = BTreeSet<&'c str>;

/// Those of a module, if it has a star import.
pub(crate) fn names_with_star(root: Node, code: &str) -> BTreeSet<String> {
    let mut names = Names::new();
    if has_star(root) {
        add_used(root, code, &mut names);
    }
    names.into_iter().map(str::to_string).collect()
}

/// Adds the names that `node` uses, without the attributes of objects and the variables of the
/// functions in it.
fn add_used<'c>(node: Node, code: &'c str, names: &mut Names<'c>) {
    match node.kind() {
        "identifier" => _ = names.insert(&code[node.byte_range()]),
        "import_statement" | "import_from_statement" => {}
        "attribute" => add_field(node, "object", code, names),
        "keyword_argument" => add_field(node, "value", code, names),
        "function_definition" | "lambda" => {
            let mut bound = Names::new();
            let parameters = node.child_by_field_name("parameters");
            for parameter in parameters.map(named_operands).unwrap_or_default() {
                add_field(parameter, "value", code, names);
                add_field(parameter, "type", code, names);
                let name = parameter.child_by_field_name("name");
                let name = name.or_else(|| match parameter.kind() {
                    "typed_parameter" => parameter.named_child(0),
                    _ => Some(parameter),
                });
                name.into_iter().for_each(|n| add_used(n, code, &mut bound));
            }
            add_field(node, "return_type", code, names);
            let mut used = Names::new();
            if let Some(body) = node.child_by_field_name("body") {
                add_bound(body, code, &mut bound);
                add_used(body, code, &mut used);
            }
            names.extend(used.difference(&bound));
        }
        _ => named_operands(node)
            .into_iter()
            .for_each(|child| add_used(child, code, names)),
    }
}

fn add_field<'c>(node: Node, field: &str, code: &'c str, names: &mut Names<'c>) {
    if let Some(node) = node.child_by_field_name(field) {
        add_used(node, code, names);
    }
}

/// Adds the variables that `node`, code of a function, sets.
fn add_bound<'c>(node: Node, code: &'c str, bound: &mut Names<'c>) {
    match node.kind() {
        "function_definition" | "class_definition" | "lambda" => return,
        "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause" => {
            node.child_by_field_name("left")
                .into_iter()
                .for_each(|target| add_targets(target, code, bound));
        }
        "named_expression" => add_field(node, "name", code, bound),
        "as_pattern_target" => add_targets(node, code, bound),
        _ => {}
    }
    for child in named_operands(node) {
        add_bound(child, code, bound);
    }
}

/// `a, (b, *c)`, but nothing of `a.b` and `a[b]`.
fn add_targets<'c>(target: Node, code: &'c str, bound: &mut Names<'c>) {
    match target.kind() {
        "identifier" => _ = bound.insert(&code[target.byte_range()]),
        "attribute" | "subscript" => {}
        _ => named_operands(target)
            .into_iter()
            .for_each(|child| add_targets(child, code, bound)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::parse::plain_source;

    #[test]
    fn names_that_the_code_does_not_bind() {
        for (code, expected) in [
            ("a.b(c=d)", &["a", "d"][..]),
            (
                "def f(a, b=c, *d: e, **g) -> h:\n    a + b + d + g + i",
                &["c", "e", "h", "i"],
            ),
            (
                "def f():\n    a = b\n    for c, (d, *e) in g:\n        print(a, c, d, e)",
                &["b", "g", "print"],
            ),
            (
                "def f():\n    with a as b:\n        b.c()\n    d.e = [g for g in h if (i := g)]",
                &["a", "d", "h"],
            ),
            (
                "def f(a):\n    def g(b):\n        return a + b + c\n    return g",
                &["c", "g"],
            ),
            ("x = lambda a: a + b", &["b", "x"]),
            ("import a\nfrom b import c", &[]),
        ] {
            let source = format!("from s import *\n{code}\n");
            let (source, tree) = plain_source(&source).unwrap();
            let names = names_with_star(tree.root_node(), &source);
            assert_eq!(names.iter().collect::<Vec<_>>(), expected, "{code}");
        }
        let (source, tree) = plain_source("a = b\n").unwrap();
        assert!(names_with_star(tree.root_node(), &source).is_empty());
    }
}
