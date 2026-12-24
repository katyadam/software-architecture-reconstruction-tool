//! The base classes and methods of each class.

use std::collections::BTreeMap;

use models::ir::syntax::DeclaredClass;
use statix::{strings::hash_text, util::named_operands};
use tree_sitter::Node;

/// By name; classes of the same name are one with the methods of all.
pub fn declared_classes(root: Node, code: &str) -> BTreeMap<String, DeclaredClass> {
    let mut classes: BTreeMap<String, DeclaredClass> = BTreeMap::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        pending.extend(named_operands(node));
        let Some(name) = name_of(node, "class_definition", code) else {
            continue;
        };
        let class = classes.entry(name.to_string()).or_default();
        let bases = node.child_by_field_name("superclasses");
        let bases = bases.map(named_operands).unwrap_or_default().into_iter();
        // `metaclass=M` is no base.
        let bases = bases.filter(|base| base.kind() != "keyword_argument");
        class
            .bases
            .extend(bases.map(|base| code[base.byte_range()].to_string()));
        let body = node.child_by_field_name("body");
        for member in body.map(named_operands).unwrap_or_default() {
            let method = member.child_by_field_name("definition").unwrap_or(member);
            if let Some(name) = name_of(method, "function_definition", code) {
                let hashes = class.methods.entry(name.to_string()).or_default();
                hashes.push(hash_text(&code[method.byte_range()]));
            } else {
                // `find = other` and methods in an `if`: no definition that is known to count.
                for name in names_in(member, code) {
                    class.methods.entry(name).or_default().push(String::new());
                }
            }
        }
    }
    classes
}

/// The methods and variables that a statement in the body of a class binds.
fn names_in(statement: Node, code: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut pending = vec![statement];
    while let Some(node) = pending.pop() {
        match node.kind() {
            "function_definition" => names.extend(node.child_by_field_name("name")),
            "assignment" if node.child_by_field_name("right").is_some() => {
                // Also of `a = find = x` and `find, a = x`.
                let left = node.child_by_field_name("left");
                pending.extend(node.child_by_field_name("right"));
                pending.extend(left);
            }
            "identifier" => names.push(node),
            "class_definition" | "lambda" => {}
            _ => pending.extend(named_operands(node)),
        }
    }
    let text = |name: Node| code[name.byte_range()].to_string();
    names.into_iter().map(text).collect()
}

fn name_of<'c>(node: Node, kind: &str, code: &'c str) -> Option<&'c str> {
    let name = node.child_by_field_name("name")?;
    (node.kind() == kind).then(|| &code[name.byte_range()])
}
