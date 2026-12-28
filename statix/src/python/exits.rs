//! Calls that never return.

use tree_sitter::Node;

use crate::util::{named_operands, node_text};

/// Modules whose `abort` always raises.
const ABORTS: [&str; 4] = [
    "flask",
    "flask_restful",
    "flask_restx",
    "werkzeug.exceptions",
];

/// A call that ends the program or the request.
pub(super) fn is_exit(node: Node, source: &str) -> bool {
    let callee = node.child_by_field_name("function");
    let Some(name) = callee.and_then(|callee| node_text(callee, source).ok()) else {
        return false;
    };
    match name.as_str() {
        "sys.exit" | "os._exit" => true,
        "exit" | "quit" => !source.contains(&format!("def {name}(")),
        _ if name.contains("abort") => is_abort(node, &name, source),
        _ => false,
    }
}

/// Is `name` the `abort` of a framework where `node` stands? Its nearest binding tells.
fn is_abort(node: Node, name: &str, source: &str) -> bool {
    let (object, function) = name.rsplit_once('.').unwrap_or(("", name));
    let bound = if object.is_empty() { name } else { object };
    let text = |node: Node| node_text(node, source).unwrap_or_default();
    let is_framework = |module: &str| ABORTS.contains(&module);
    // Does this statement bind the name, and to the right one?
    let binds = |stmt: Node| {
        let cursor = &mut stmt.walk();
        let named = stmt.children_by_field_name("name", cursor);
        let mut parts = named.collect::<Vec<_>>().into_iter();
        // Of `x as y`: `y`.
        let part =
            parts.find(|part| text(part.child_by_field_name("alias").unwrap_or(*part)) == bound)?;
        let original = text(part.child_by_field_name("name").unwrap_or(part));
        Some(match stmt.child_by_field_name("module_name") {
            Some(module) => object.is_empty() && original == "abort" && is_framework(&text(module)),
            None => function == "abort" && !object.is_empty() && is_framework(&original),
        })
    };
    let mut around = std::iter::successors(node.parent(), Node::parent);
    around
        .find_map(|scope| named_operands(scope).into_iter().rev().find_map(binds))
        .unwrap_or(false)
}
