use std::sync::OnceLock;
use std::str::FromStr;

use models::{Argument, HttpMethod, RestCall};
use tree_sitter::{Query, QueryCursor, StreamingIterator, Tree};

/// Matches `receiver.METHOD(url, ...)` where METHOD is an HTTP verb.
const HTTP_METHOD_CALL_QUERY: &str = r#"
(call_expression
  function: (member_expression
    property: (property_identifier) @method
    (#match? @method "^(get|post|put|delete|patch|head|options)$"))
  arguments: (arguments . (_) @url))
"#;

/// Matches `fetch(url, ...)` — the native browser/Node fetch API.
const FETCH_CALL_QUERY: &str = r#"
(call_expression
  function: (identifier) @fn
  (#eq? @fn "fetch")
  arguments: (arguments . (_) @url))
"#;

fn http_method_call_query_js() -> &'static Query {
    static Q: OnceLock<Query> = OnceLock::new();
    Q.get_or_init(|| {
        Query::new(&tree_sitter_javascript::LANGUAGE.into(), HTTP_METHOD_CALL_QUERY)
            .expect("Failed to compile JS HTTP method call query")
    })
}

fn http_method_call_query_ts() -> &'static Query {
    static Q: OnceLock<Query> = OnceLock::new();
    Q.get_or_init(|| {
        Query::new(
            &tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            HTTP_METHOD_CALL_QUERY,
        )
        .expect("Failed to compile TS HTTP method call query")
    })
}

fn fetch_query_js() -> &'static Query {
    static Q: OnceLock<Query> = OnceLock::new();
    Q.get_or_init(|| {
        Query::new(&tree_sitter_javascript::LANGUAGE.into(), FETCH_CALL_QUERY)
            .expect("Failed to compile JS fetch query")
    })
}

fn fetch_query_ts() -> &'static Query {
    static Q: OnceLock<Query> = OnceLock::new();
    Q.get_or_init(|| {
        Query::new(
            &tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            FETCH_CALL_QUERY,
        )
        .expect("Failed to compile TS fetch query")
    })
}

pub struct RestCallsExtractor;

impl RestCallsExtractor {
    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<RestCall> {
        let is_ts = file_name.ends_with(".ts") || file_name.ends_with(".tsx");
        let (method_query, fetch_query) = if is_ts {
            (http_method_call_query_ts(), fetch_query_ts())
        } else {
            (http_method_call_query_js(), fetch_query_js())
        };

        let mut restcalls = Vec::new();
        restcalls.extend(self.extract_method_calls(code, tree, file_name, method_query));
        restcalls.extend(self.extract_fetch_calls(code, tree, file_name, fetch_query));
        restcalls
    }

    fn extract_method_calls(
        &self,
        code: &str,
        tree: &Tree,
        file_name: &str,
        query: &Query,
    ) -> Vec<RestCall> {
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut restcalls = Vec::new();

        while let Some(m) = matches.next() {
            let mut method_str = String::new();
            let mut url_text = String::new();

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "method" => method_str = text.to_string(),
                    "url" => url_text = text.to_string(),
                    _ => {}
                }
            }

            if let Some(restcall) = build_restcall(
                &method_str,
                &url_text,
                file_name,
            ) {
                restcalls.push(restcall);
            }
        }
        restcalls
    }

    fn extract_fetch_calls(
        &self,
        code: &str,
        tree: &Tree,
        file_name: &str,
        query: &Query,
    ) -> Vec<RestCall> {
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut restcalls = Vec::new();

        while let Some(m) = matches.next() {
            let mut url_text = String::new();
            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                if query.capture_names()[capture.index as usize] == "url" {
                    url_text = text.to_string();
                }
            }
            // shortcut: fetch() without options defaults to GET; method in options not parsed
            if let Some(restcall) = build_restcall("get", &url_text, file_name) {
                restcalls.push(restcall);
            }
        }
        restcalls
    }
}

fn build_restcall(method_str: &str, url_text: &str, file_name: &str) -> Option<RestCall> {
    let http_method = HttpMethod::from_str(&method_str.to_uppercase()).ok()?;
    let target_uri = clean_js_url(url_text);
    // Skip string literals that don't look like URLs (e.g. dict.get("key"))
    let is_literal = url_text.starts_with('"') || url_text.starts_with('\'') || url_text.starts_with('`');
    if is_literal && !target_uri.contains('/') && !target_uri.starts_with("http") {
        return None;
    }
    Some(RestCall {
        function_name: String::new(),
        function_hash: String::new(),
        call_arguments: vec![Argument {
            assigned_variable: "url".to_string(),
            value: target_uri.clone(),
            datatype: None,
        }],
        http_method,
        target_uri,
        file_path: file_name.to_string(),
    })
}

fn clean_js_url(raw: &str) -> String {
    raw.trim_matches(|c| c == '"' || c == '\'' || c == '`').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree_sitter::Parser;

    fn parse(code: &str, file_name: &str) -> tree_sitter::Tree {
        let mut parser = Parser::new();
        if file_name.ends_with(".ts") || file_name.ends_with(".tsx") {
            parser
                .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
                .unwrap();
        } else {
            parser
                .set_language(&tree_sitter_javascript::LANGUAGE.into())
                .unwrap();
        }
        parser.parse(code, None).unwrap()
    }

    fn extract(code: &str, file_name: &str) -> Vec<RestCall> {
        let tree = parse(code, file_name);
        RestCallsExtractor.extract(code, &tree, file_name)
    }

    #[test]
    fn axios_get_js() {
        let code = r#"
const result = await axios.get('http://order-service/api/orders');
"#;
        let calls = extract(code, "client.js");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].http_method, HttpMethod::GET);
        assert_eq!(calls[0].target_uri, "http://order-service/api/orders");
    }

    #[test]
    fn axios_post_ts() {
        let code = r#"
await this.httpService.post(`${this.baseUrl}/api/orders`, body);
"#;
        let calls = extract(code, "service.ts");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].http_method, HttpMethod::POST);
    }

    #[test]
    fn fetch_get_js() {
        let code = r#"
const res = await fetch('/api/users');
"#;
        let calls = extract(code, "api.js");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].http_method, HttpMethod::GET);
        assert_eq!(calls[0].target_uri, "/api/users");
    }

    #[test]
    fn skip_non_url_get() {
        // dict.get("key") — not an HTTP call
        let code = r#"
const v = map.get("somekey");
"#;
        let calls = extract(code, "util.js");
        assert!(calls.is_empty(), "got: {:?}", calls);
    }

    #[test]
    fn axios_delete_ts() {
        let code = r#"
await axios.delete('/api/users/' + id);
"#;
        let calls = extract(code, "service.ts");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].http_method, HttpMethod::DELETE);
    }
}
