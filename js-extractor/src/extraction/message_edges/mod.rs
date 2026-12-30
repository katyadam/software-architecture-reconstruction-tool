mod grpc;

use models::MessageEdge;
use tree_sitter::Tree;

use crate::extraction::message_edges::grpc::GrpcEdgesExtractor;

pub struct MessageEdgesExtractor;

impl MessageEdgesExtractor {
    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<MessageEdge> {
        let mut edges = Vec::new();
        edges.extend(GrpcEdgesExtractor.extract(code, tree, file_name));
        edges
    }
}
