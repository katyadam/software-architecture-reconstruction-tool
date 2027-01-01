// Extracted at Pass 1 (syntactic) rather than Pass 2: the JS call_statements
// extractor does not populate Argument.value, so URLs are unavailable at Pass 2.

use std::str::FromStr;
use std::sync::OnceLock;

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

// Each query is compiled once per grammar. A query compiled against the JS grammar
// embeds JS node-type IDs and returns no matches when run against a TS-parsed tree,
// so we keep separate instances for JS and TS.
fn http_method_call_query_js() -> &'static Query {
    static Q: OnceLock<Query> = OnceLock::new();
    Q.get_or_init(|| {
        Query::new(
            &tree_sitter_javascript::LANGUAGE.into(),
            HTTP_METHOD_CALL_QUERY,
        )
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
        let (method_q, fetch_q) = if is_ts {
            (http_method_call_query_ts(), fetch_query_ts())
        } else {
            (http_method_call_query_js(), fetch_query_js())
        };
        // shortcut: fetch() without options defaults to GET; method in options object not parsed
        let mut restcalls = self.run_query(code, tree, file_name, method_q, None);
        restcalls.extend(self.run_query(code, tree, file_name, fetch_q, Some(HttpMethod::GET)));
        restcalls
    }

    /// Runs one query and builds restcalls from its `@method` / `@url` captures.
    /// `method_override` is used when the query has no `@method` capture (e.g. fetch).
    fn run_query(
        &self,
        code: &str,
        tree: &Tree,
        file_name: &str,
        query: &Query,
        method_override: Option<HttpMethod>,
    ) -> Vec<RestCall> {
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut restcalls = Vec::new();

        while let Some(m) = matches.next() {
            let mut method_str = method_override.map(|m| m.as_str().to_lowercase());
            let mut url_text = String::new();

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "method" => method_str = Some(text.to_string()),
                    "url" => url_text = text.to_string(),
                    _ => {}
                }
            }

            if let Some(method) = method_str {
                if let Some(restcall) = build_restcall(&method, &url_text, file_name) {
                    restcalls.push(restcall);
                }
            }
        }
        restcalls
    }
}

fn build_restcall(method_str: &str, url_text: &str, file_name: &str) -> Option<RestCall> {
    let http_method = HttpMethod::from_str(&method_str.to_uppercase()).ok()?;
    let target_uri = clean_js_url(url_text);
    // String literals without `/` or `http` are not URLs — they are non-HTTP method calls
    // that happen to share a verb name (e.g. `cache.get("key")`, `map.delete("x")`).
    let is_literal =
        url_text.starts_with('"') || url_text.starts_with('\'') || url_text.starts_with('`');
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
    if raw.starts_with('`') {
        normalize_template_literal(raw.trim_matches('`'))
    } else {
        raw.trim_matches(|c| c == '"' || c == '\'').to_string()
    }
}

/// Converts JS template-literal interpolations to RFC 6570 URI-template placeholders:
/// `${expr}` → `{expr}`. Called only for backtick strings.
fn normalize_template_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' && chars.peek() == Some(&'{') {
            chars.next(); // consume '{'
            out.push('{');
            for c2 in chars.by_ref() {
                if c2 == '}' {
                    out.push('}');
                    break;
                }
                out.push(c2);
            }
        } else {
            out.push(c);
        }
    }
    out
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
        assert_eq!(calls[0].target_uri, "{this.baseUrl}/api/orders");
    }

    #[test]
    fn template_literal_path_variable() {
        let code = r#"
await axios.get(`/api/users/${userId}/orders`);
"#;
        let calls = extract(code, "client.js");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].target_uri, "/api/users/{userId}/orders");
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
