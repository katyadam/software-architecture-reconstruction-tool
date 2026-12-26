//! Classes that code hands on as a value: something that is not seen can make objects of them.

use models::ir::syntax::DeclaredTypes;
use statix::util::named_operands;
use tree_sitter::Node;

/// Names that hand on each subclass of a class.
pub const ALL_SUBCLASSES: [&str; 2] = ["__subclasses__", "__init_subclass__"];

/// Calls that only ask for a class.
const TESTS: [&str; 4] = ["isinstance", "issubclass", "super", "cast"];

/// Is `name` that of a class, as is usual?
pub fn is_class_name(name: &str) -> bool {
    let name = name.trim_start_matches('_');
    name.starts_with(char::is_uppercase)
}

/// Adds the class that `node` hands on to `class_values`: `return C`, `[C]`, `"app.C"`,
/// `@register class C`.
pub(super) fn mark_value(types: &mut DeclaredTypes, node: Node, code: &str) {
    let text = &code[node.byte_range()];
    let name = match node.kind() {
        "identifier" if ALL_SUBCLASSES.contains(&text) => Some(text),
        "identifier" => (is_class_name(text) && is_value(node, code)).then_some(text),
        "string_content" => {
            let is_path = |c: char| c.is_alphanumeric() || "_.:".contains(c);
            let last = text.rsplit(['.', ':']).next().unwrap_or(text);
            let is_class = text.chars().all(is_path) && is_class_name(last);
            (is_class && is_value(node, code)).then_some(last)
        }
        "class_definition" => {
            let name = node.child_by_field_name("name");
            let name = name.map(|name| &code[name.byte_range()]);
            name.filter(|_| is_registered(node, code))
        }
        _ => None,
    };
    if let Some(name) = name.filter(|name| !types.class_values.contains(*name)) {
        types.class_values.insert(name.to_string());
    }
}

/// Is `node` more than a call, a base, an annotation, a test or a member of the class?
fn is_value(node: Node, code: &str) -> bool {
    let mut inner = node;
    while let Some(around) = inner.parent() {
        let is_first = inner == node;
        match around.kind() {
            "call" => {
                let function = around.child_by_field_name("function");
                let is_called = is_first && function == Some(inner);
                if is_called || function.is_some_and(|f| TESTS.contains(&&code[f.byte_range()])) {
                    return false;
                }
            }
            "attribute" if is_first => return false,
            "type" | "class_definition" | "import_statement" | "import_from_statement" => {
                return false;
            }
            "assignment" => {
                let target = around.child_by_field_name("left");
                return target != Some(inner)
                    && target.is_none_or(|t| &code[t.byte_range()] != "__all__");
            }
            "block" | "module" => break,
            _ => {}
        }
        inner = around;
    }
    true
}

/// Has the class a decorator that can keep it?
fn is_registered(class: Node, code: &str) -> bool {
    let around = class.parent();
    let around = around.filter(|around| around.kind() == "decorated_definition");
    let mut decorators = around.map(named_operands).unwrap_or_default().into_iter();
    decorators
        .any(|node| node.kind() == "decorator" && !code[node.byte_range()].contains("dataclass"))
}
