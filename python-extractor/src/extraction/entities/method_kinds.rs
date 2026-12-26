//! Which methods of a class are properties, and which ones are there for subclasses to replace.

use statix::util::named_operands;
use tree_sitter::Node;

/// Does the decorator of `member`, a method with its decorators, make it an attribute:
/// `@property`, `@functools.cached_property`? Not `@x.setter`.
pub(super) fn is_property(member: Node, code: &str) -> bool {
    decorators(member, code).any(|name| name.ends_with("property"))
}

/// Has `method` no own value: `@abstractmethod`, or a body that only raises
/// `NotImplementedError` or does nothing?
pub(super) fn is_abstract(member: Node, method: Node, code: &str) -> bool {
    let body = method.child_by_field_name("body");
    let is_empty = |statement: Node| {
        let text = &code[statement.byte_range()];
        let is_text = || {
            let text = statement.named_child(0);
            text.is_some_and(|text| matches!(text.kind(), "string" | "ellipsis"))
        };
        match statement.kind() {
            "pass_statement" => true,
            "raise_statement" => text.contains("NotImplementedError"),
            "expression_statement" => is_text(),
            _ => false,
        }
    };
    let mut body = body.map(named_operands).unwrap_or_default().into_iter();
    decorators(member, code).any(|name| name.starts_with("abstract")) || body.all(is_empty)
}

/// The last names of the decorators, without their arguments.
fn decorators<'c>(member: Node, code: &'c str) -> impl Iterator<Item = &'c str> {
    let decorators = named_operands(member).into_iter();
    let decorators = decorators.filter(|node| node.kind() == "decorator");
    decorators.map(|node| {
        let written = code[node.byte_range()].trim_start_matches('@');
        let name = written.split('(').next().unwrap_or(written).trim();
        name.rsplit('.').next().unwrap_or(name)
    })
}
