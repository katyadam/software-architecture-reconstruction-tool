//! Implicit discovery routes: a class annotated `@EnableZuulProxy` routes
//! `/<serviceId>/**` to every registered service.

use std::sync::OnceLock;

use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

const ANNOTATION: &str = "EnableZuulProxy";
const QUERY: &str = r#"
[(marker_annotation name: (_) @name)
 (annotation name: (_) @name)]
"#;

fn query() -> Option<&'static Query> {
    static Q: OnceLock<Option<Query>> = OnceLock::new();
    Q.get_or_init(|| Query::new(&tree_sitter_java::LANGUAGE.into(), QUERY).ok())
        .as_ref()
}

/// Whether the Java source `code` has an `@EnableZuulProxy` annotation.
pub fn enables_proxy(code: &str) -> bool {
    if !code.contains(ANNOTATION) {
        return false;
    }
    let mut parser = Parser::new();
    let (Ok(()), Some(query)) = (
        parser.set_language(&tree_sitter_java::LANGUAGE.into()),
        query(),
    ) else {
        return false;
    };
    let Some(tree) = parser.parse(code, None) else {
        return false;
    };
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
    while let Some(m) = matches.next() {
        for c in m.captures {
            let name = c.node.utf8_text(code.as_bytes()).unwrap_or_default();
            if name.rsplit('.').next() == Some(ANNOTATION) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annotation_found() {
        let code = "@SpringBootApplication\n@EnableZuulProxy\npublic class G {}";
        assert!(enables_proxy(code));
    }

    #[test]
    fn comment_is_not_annotation() {
        let code = "// @EnableZuulProxy\n@EnableZuulServer\npublic class G {}";
        assert!(!enables_proxy(code));
    }
}
