mod blocks;
pub mod env_lookup;
mod exits;
pub mod imports;
pub mod loop_elements;
mod loop_values;
pub mod matcher;
pub mod own_class;
pub mod parser;
mod table_calls;
mod text_methods;

/// Tree-sitter node kinds that carry an identifier in the Python grammar.
pub const IDENTIFIER_KINDS: &[&str] = &["identifier"];

/// Construct the Python tree-sitter `Language` handle. Wrapper so callers
/// outside `statix` do not have to import `tree_sitter_python` directly.
pub fn ts_language() -> tree_sitter::Language {
    tree_sitter_python::LANGUAGE.into()
}

/// The hash that identifies the function `function`. A second definition of it, as in `try` and
/// `except`, replaces the first one: both are one function.
pub fn function_hash(function: tree_sitter::Node, code: &str) -> String {
    crate::function_hash::hash_in_file(function, code, None)
}
