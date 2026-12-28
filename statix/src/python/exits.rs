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

/// Does an import above `node` give `name` the `abort` of a framework?
fn is_abort(node: Node, name: &str, source: &str) -> bool {
    let (object, function) = name.rsplit_once('.').unwrap_or(("", name));
    let text = |node: Node| node_text(node, source).unwrap_or_default();
    // Of `x as y`: `x` and `y`.
    let names = |import: Node| -> Vec<(String, String)> {
        let pair = |part: Node| {
            let field = |field| part.child_by_field_name(field).map(text);
            let name = field("name").unwrap_or_else(|| text(part));
            (name.clone(), field("alias").unwrap_or(name))
        };
        let cursor = &mut import.walk();
        import
            .children_by_field_name("name", cursor)
            .map(pair)
            .collect()
    };
    let is_framework = |module: &str| ABORTS.contains(&module);
    let gives = |import: Node| match import.kind() {
        "import_statement" => {
            let is_object =
                |(module, alias): &(String, String)| alias == object && is_framework(module);
            function == "abort" && names(import).iter().any(is_object)
        }
        "import_from_statement" => {
            let module = import.child_by_field_name("module_name").map(text);
            object.is_empty()
                && module.is_some_and(|module| is_framework(&module))
                && names(import).contains(&("abort".to_string(), function.to_string()))
        }
        _ => false,
    };
    std::iter::successors(node.parent(), Node::parent)
        .any(|n| named_operands(n).into_iter().any(gives))
}
