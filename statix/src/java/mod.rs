mod blocks;
mod builders;
pub mod imports;
pub mod matcher;
pub mod parser;
mod statements;
mod string_calls;
mod switch_values;
mod uri_calls;

/// Tree-sitter node kinds that carry an identifier in the Java grammar.
pub const IDENTIFIER_KINDS: &[&str] = &["identifier", "type_identifier"];

/// Construct the Java tree-sitter `Language` handle. Wrapper so callers
/// outside `statix` do not have to import `tree_sitter_java` directly.
pub fn ts_language() -> tree_sitter::Language {
    tree_sitter_java::LANGUAGE.into()
}

/// The hash that identifies the method or constructor `method`. Those of two anonymous classes can
/// have the same names around them.
pub fn method_hash(method: tree_sitter::Node, code: &str) -> String {
    crate::function_hash::hash_in_file(method, code, true)
}
