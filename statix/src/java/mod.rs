use std::ops::Range;

use tree_sitter::Node;

mod blocks;
mod builders;
pub mod client_bases;
pub mod imports;
pub mod matcher;
pub mod parser;
mod statements;
mod string_calls;
mod switch_values;
pub mod uri_calls;

/// Tree-sitter node kinds that carry an identifier in the Java grammar.
pub const IDENTIFIER_KINDS: &[&str] = &["identifier", "type_identifier"];

/// Members of a type that can have code.
const MEMBERS: &[&str] = &[
    "method_declaration",
    "constructor_declaration",
    "compact_constructor_declaration",
    "field_declaration",
    "constant_declaration",
    "enum_constant",
    "static_initializer",
    "block",
];

/// Construct the Java tree-sitter `Language` handle. Wrapper so callers
/// outside `statix` do not have to import `tree_sitter_java` directly.
pub fn ts_language() -> tree_sitter::Language {
    tree_sitter_java::LANGUAGE.into()
}

/// The hash that identifies the method or constructor `method`. Those of two anonymous classes, or
/// below two overloads, can have the same names around them.
pub fn method_hash(method: Node, code: &str) -> String {
    crate::function_hash::hash_in_file(method, code, Some(member_type))
}

/// The innermost type around `node` that is in no member with code: the only one with its names.
fn member_type(node: Node) -> Range<usize> {
    let around: Vec<Node> = std::iter::successors(node.parent(), Node::parent).collect();
    let types = around
        .iter()
        .rev()
        .take_while(|n| !MEMBERS.contains(&n.kind()));
    types.last().map_or(0..0, Node::byte_range)
}
