use tree_sitter::{Query, Tree};

/// Strategy trait for tree-sitter-based extraction of a single element type T.
/// Each extractor is a zero-size struct that holds a lazily-compiled Query and
/// implements the extraction logic from matched captures.
pub trait Extractor<T> {
    fn query(&self) -> &'static Query;

    fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<T>;
}
