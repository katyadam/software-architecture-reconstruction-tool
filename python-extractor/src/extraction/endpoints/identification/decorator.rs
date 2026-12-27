use std::sync::OnceLock;

use crate::extraction::callables::parser::parse_parameters;
use crate::extraction::common::find_enclosing_information;
use crate::extraction::extractor::ExtractParams;
use crate::extraction::queries::ENDPOINTS_QUERY;
use models::Parameter;
use statix::util::node_text_without_comments;
use tree_sitter::StreamingIterator;
use tree_sitter::{Query, QueryCursor};

#[derive(Debug, Clone, Default)]
pub(crate) struct DecoratorEndpointMatch {
    pub function_name: String,
    pub function_hash: String,
    pub http_method: String,
    pub uri: String,
    pub parameters: Vec<Parameter>,
    pub router_variable: Option<String>,
    pub enclosing_function: Option<String>,
    pub decorator: String,
    pub decorator_args: String,
}

pub(crate) fn decorator_query() -> &'static Query {
    static QUERY: OnceLock<Query> = OnceLock::new();

    QUERY.get_or_init(|| {
        Query::new(&tree_sitter_python::LANGUAGE.into(), ENDPOINTS_QUERY)
            .expect("Failed to compile Python Endpoints Query")
    })
}

pub(crate) fn collect_decorator_matches(params: ExtractParams<'_>) -> Vec<DecoratorEndpointMatch> {
    let query = decorator_query();
    let mut query_cursor = QueryCursor::new();
    let matches = query_cursor.matches(query, params.tree.root_node(), params.code.as_bytes());
    let mut endpoints = Vec::new();

    matches.for_each(|query_match| {
        let mut endpoint = DecoratorEndpointMatch::default();

        query_match.captures.iter().for_each(|capture| {
            let value = params.code[capture.node.start_byte()..capture.node.end_byte()].to_string();
            match query.capture_names()[capture.index as usize] {
                "function.name" => endpoint.function_name = value,
                "http.method" => endpoint.http_method = value,
                "http.uri" => {
                    let route = node_text_without_comments(capture.node, params.code);
                    endpoint.uri = normalize_python_route(&clean_python_string(&route));
                }
                "router.variable" => endpoint.router_variable = Some(value),
                "decorator" => endpoint.decorator = value,
                "decorator.args" => endpoint.decorator_args = value,
                "function.params" => endpoint.parameters.extend(parse_parameters(&value)),
                "function" => {
                    endpoint.function_hash =
                        statix::python::function_hash(capture.node, params.code);
                    // Signature is "name(params) -> ret"; keep the bare name.
                    endpoint.enclosing_function =
                        find_enclosing_information(capture.node, params.code)
                            .0
                            .and_then(|sig| sig.split('(').next().map(str::to_string));
                }
                _ => {}
            }
        });

        endpoints.push(endpoint);
    });

    endpoints
}

pub(crate) fn clean_python_string(raw: &str) -> String {
    statix::strings::clean_python_string(raw)
}

/// `<int:id>` -> `{id}`; `<path:rest>` -> `{rest:path}` as in FastAPI: it takes several segments.
pub(crate) fn normalize_python_route(route: &str) -> String {
    let mut normalized = String::new();
    let mut chars = route.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '<' {
            normalized.push(ch);
            continue;
        }

        let mut param = String::new();
        for inner in chars.by_ref() {
            if inner == '>' {
                break;
            }
            param.push(inner);
        }
        let name = param.rsplit(':').next().unwrap_or(param.as_str()).trim();
        normalized.push('{');
        normalized.push_str(name);
        if param.trim_start().starts_with("path:") {
            normalized.push_str(":path");
        }
        normalized.push('}');
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::normalize_python_route;

    #[test]
    fn converters_become_holes() {
        for (route, uri) in [
            ("/a/<id>", "/a/{id}"),
            ("/a/<int:id>/b", "/a/{id}/b"),
            ("/a/<path:rest>", "/a/{rest:path}"),
        ] {
            assert_eq!(normalize_python_route(route), uri);
        }
    }
}
