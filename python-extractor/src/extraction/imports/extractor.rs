use std::sync::OnceLock;

use models::Import;
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator};

use crate::extraction::{
    extractor::{ExtractParams, Extractor},
    queries::IMPORTS_QUERY,
};

pub struct ImportsExtractor;

impl Extractor for ImportsExtractor {
    type Item<'a> = Import;

    fn query(&self) -> &'static Query {
        static QUERY: OnceLock<Query> = OnceLock::new();

        QUERY.get_or_init(|| {
            Query::new(&tree_sitter_python::LANGUAGE.into(), IMPORTS_QUERY)
                .expect("Failed to compile Python Imports Query")
        })
    }

    fn extract<'a>(&self, params: ExtractParams<'a>) -> Vec<Self::Item<'a>> {
        let query = self.query();

        let mut query_cursor = QueryCursor::new();
        let matches = query_cursor.matches(query, params.tree.root_node(), params.code.as_bytes());
        let mut imports: Vec<Import> = vec![];
        matches.for_each(|m| {
            let mut import = Import::from_parts("", "", "", "", "");
            for capture in m.captures {
                let value = params.code[capture.node.byte_range()].to_string();
                let kind = query.capture_names()[capture.index as usize];
                read_part(&mut import, kind, value, capture.node);
            }
            imports.push(import);
        });
        imports
    }
}

/// Adds the `value` of the capture `kind`, the source of `node`.
fn read_part(import: &mut Import, kind: &str, value: String, node: Node) {
    match kind {
        "import.module" => {
            import.orig_module = value.clone();
            import.module_alias = value.clone();
            import.codeword = value;
        }
        "aliased_import.module" => {
            (import.orig_module, import.module_alias) = with_alias(&value);
            import.codeword = import.module_alias.clone();
        }
        "from_import.module" => {
            import.orig_module = value.clone();
            import.module_alias = value;
        }
        "from_import.names" => {
            import.orig_name = value.clone();
            import.name_alias = value.clone();
            import.codeword = value;
        }
        "from_aliased_import.names" => {
            (import.orig_name, import.name_alias) = with_alias(&value);
            import.codeword = import.name_alias.clone();
        }
        "from_import.star" => {
            let around = node.parent().and_then(|star| star.parent());
            if around.is_some_and(|around| around.kind() == "module") {
                import.name_alias = value.clone();
            }
            import.orig_name = value.clone();
            import.codeword = value;
        }
        _ => {}
    }
}

/// The two names of `x as y`.
fn with_alias(source: &str) -> (String, String) {
    let (name, alias) = source.split_once(" as ").unwrap_or((source, source));
    (name.trim().to_string(), alias.trim().to_string())
}
