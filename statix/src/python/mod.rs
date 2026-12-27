mod blocks;
pub mod env_lookup;
pub mod imports;
mod loop_values;
pub mod matcher;
pub mod own_class;
pub mod parser;
mod text_methods;

/// Tree-sitter node kinds that carry an identifier in the Python grammar.
pub const IDENTIFIER_KINDS: &[&str] = &["identifier"];

/// Construct the Python tree-sitter `Language` handle. Wrapper so callers
/// outside `statix` do not have to import `tree_sitter_python` directly.
pub fn ts_language() -> tree_sitter::Language {
    tree_sitter_python::LANGUAGE.into()
}
