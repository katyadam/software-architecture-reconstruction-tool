//! Which methods of a class are properties, and which ones are there for subclasses to replace.

use statix::util::named_operands;
use tree_sitter::Node;

/// Does the decorator of `member`, a method with its decorators, make it an attribute:
/// `@property`, `@functools.cached_property`? Not `@x.setter`.
pub(super) fn is_property(member: Node, code: &str) -> bool {
    decorators(member, code).any(|name| name.ends_with("property"))
}

/// Has `method` no own value, and does the code say so: `@abstractmethod`, or a body that raises
/// `NotImplementedError` in any case? `Some(false)` if the body does nothing.
pub(super) fn abstract_kind(member: Node, method: Node, code: &str) -> Option<bool> {
    // Not what gives the value.
    let is_other = |name: &str| matches!(name, "setter" | "deleter" | "overload");
    if decorators(member, code).any(is_other) {
        return None;
    }
    let body = method.child_by_field_name("body");
    let body = body.map(named_operands).unwrap_or_default();
    let is_raise = |statement: &Node| {
        let text = &code[statement.byte_range()];
        statement.kind() == "raise_statement" && text.contains("NotImplementedError")
    };
    // Without a branch or a `return` before it.
    let is_simple = |s: &Node| matches!(s.kind(), "expression_statement" | "raise_statement");
    let is_raised = body.last().is_some_and(is_raise) && body.iter().all(is_simple);
    let is_empty = |statement: &Node| {
        let text = statement.named_child(0);
        let is_text = text.is_some_and(|text| matches!(text.kind(), "string" | "ellipsis"));
        statement.kind() == "pass_statement"
            || statement.kind() == "expression_statement" && is_text
    };
    let is_said = decorators(member, code).any(|name| name.starts_with("abstract"));
    (is_said || is_raised || body.iter().all(is_empty)).then_some(is_said || is_raised)
}

/// Does `getter`, the source of a property, read an attribute that `member`, its setter, sets?
/// Then its value depends on `x.name = value`.
pub(super) fn is_fed_by(getter: &str, member: Node, code: &str) -> bool {
    if !decorators(member, code).any(|name| name == "setter") {
        return false;
    }
    let mut pending = vec![member];
    while let Some(node) = pending.pop() {
        let target = node.child_by_field_name("left");
        let target = target.map(|target| &code[target.byte_range()]);
        if target.is_some_and(|t| t.starts_with("self.") && getter.contains(t)) {
            return true;
        }
        pending.extend(named_operands(node));
    }
    false
}

/// The last names of the decorators, without their arguments.
fn decorators<'c>(member: Node, code: &'c str) -> impl Iterator<Item = &'c str> {
    let decorators = named_operands(member).into_iter();
    let decorators = decorators.filter(|node| node.kind() == "decorator");
    decorators.map(|node| {
        let written = code[node.byte_range()].trim_start_matches('@');
        let written = written.split('#').next().unwrap_or(written);
        let name = written.split('(').next().unwrap_or(written).trim();
        name.rsplit('.').next().unwrap_or(name)
    })
}
