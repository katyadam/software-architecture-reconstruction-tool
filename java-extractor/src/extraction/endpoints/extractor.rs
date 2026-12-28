use std::sync::OnceLock;

use crate::{
    extraction::{
        enclosing_lookup::get_hashed_node_value,
        endpoints::{
            annotations::{
                are_annotations_specifying_endpoint, expand_annotations,
                get_annotations_from_modifiers, is_subresource_locator,
            },
            declaring_type::{DeclaringType, declaring_type},
        },
        extractor::Extractor,
        queries::ENDPOINTS_QUERY,
    },
    parsing::parameters::parse_callable_params,
};
use models::{Endpoint, HttpMethod};
use tree_sitter::{Query, QueryCursor, StreamingIterator, Tree};

pub struct EndpointsExtractor;
impl Extractor<Endpoint> for EndpointsExtractor {
    fn query(&self) -> &'static Query {
        static QUERY: OnceLock<Query> = OnceLock::new();

        QUERY.get_or_init(|| {
            Query::new(&tree_sitter_java::LANGUAGE.into(), ENDPOINTS_QUERY)
                .expect("Failed to compile Java Endpoints Query")
        })
    }

    fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<Endpoint> {
        let query = self.query();
        let mut query_cursor = QueryCursor::new();
        let mut matches = query_cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut endpoints = Vec::new();

        while let Some(m) = matches.next() {
            let mut annotations: Vec<String> = Vec::new();
            let mut return_type: Option<String> = None;
            let mut callable_name: Option<String> = None;
            let mut stringified_params: Option<String> = None;
            let mut function_hash: Option<String> = None;
            let mut declaring = None;
            for capture in m.captures {
                let capture_text =
                    &code.as_bytes()[capture.node.start_byte()..capture.node.end_byte()];
                let value = String::from_utf8_lossy(capture_text).to_string();
                match query.capture_names()[capture.index as usize] {
                    "return_type" => return_type = Some(value),
                    "callable_name" => callable_name = Some(value),
                    "callable_params" => stringified_params = Some(value),
                    "modifiers" => annotations = get_annotations_from_modifiers(capture.node, code),
                    "callable" => {
                        function_hash = Some(get_hashed_node_value(capture.node, code));
                        // ponytail: re-reads the type's annotations per method (methods x
                        // annotation size); cache per type node id if that ever shows up.
                        declaring = declaring_type(capture.node, code);
                    }
                    _ => (),
                }
            }
            if function_hash.is_none()
                || !are_annotations_specifying_endpoint(&annotations)
                || is_subresource_locator(&annotations)
                || declaring
                    .as_ref()
                    .is_some_and(DeclaringType::is_feign_client)
            {
                continue;
            }
            let normalized_stringified_params =
                statix::strings::normalize_whitespace(&stringified_params.unwrap_or_default());

            let endpoint = Endpoint {
                function_name: return_type.unwrap_or_default()
                    + " "
                    + &callable_name.unwrap_or_default()
                    + &normalized_stringified_params.clone(),
                parameters: parse_callable_params(&normalized_stringified_params),
                function_hash: function_hash.unwrap_or_default(),
                http_method: HttpMethod::GET,
                uri: "".to_string(),
                file_path: file_name.to_string(),
                declaring_type: declaring.map(|t| t.path),
                ..Default::default()
            };
            endpoints.extend(expand_annotations(endpoint, &annotations));
        }
        endpoints
    }
}
