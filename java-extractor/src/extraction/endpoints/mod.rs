pub(crate) mod annotations;
pub mod application_paths;
pub mod declaring_type;
pub mod extractor;
pub mod route_facts;
pub mod spring_data_rest;

use models::Endpoint;
use tree_sitter::Tree;

use crate::extraction::extractor::Extractor;

/// Endpoints of the annotated methods and of the repositories in a file.
pub(crate) fn file_endpoints(code: &str, tree: &Tree, file_path: &str) -> Vec<Endpoint> {
    let mut endpoints = extractor::EndpointsExtractor.extract(code, tree, file_path);
    endpoints.extend(spring_data_rest::repository_endpoints(
        code, tree, file_path,
    ));
    endpoints
}
