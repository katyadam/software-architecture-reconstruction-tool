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

#[cfg(test)]
mod tests {
    use super::*;
    use models::MessageRole;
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

    fn extract(code: &str, file_name: &str) -> Vec<MessageEdge> {
        let tree = parse(code, file_name);
        MessageEdgesExtractor.extract(code, &tree, file_name)
    }

    #[test]
    fn mali_add_service() {
        let code = r#"
import Mali from 'mali'
const app = new Mali()
app.addService(file, 'Subscriptions', options)
app.addService(health, 'Health', options)
"#;
        let edges = extract(code, "test.js");
        assert_eq!(edges.len(), 2);
        let services: Vec<_> = edges.iter().map(|e| e.destination.as_str()).collect();
        assert!(services.contains(&"Subscriptions"), "got: {:?}", services);
        assert!(services.contains(&"Health"), "got: {:?}", services);
        assert!(edges.iter().all(|e| e.role == MessageRole::Consumer));
    }

    #[test]
    fn mali_use_method_handler() {
        let code = r#"
app.use('grpc.health.v1.Health', 'Check', (ctx) => (ctx.res = { status: 1 }))
"#;
        let edges = extract(code, "test.js");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].destination, "grpc.health.v1.Health/Check");
    }

    #[test]
    fn grpc_new_client_stub() {
        let code = r#"
const { Subscriptions } = grpc.loadPackageDefinition(loader.loadSync(protoPath, defaults))
export default {
  subscriptions: promisifyAll(new Subscriptions(subscriptionsUrl, grpc.credentials.createInsecure())),
}
"#;
        let edges = extract(code, "test.js");
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].role, MessageRole::Producer);
        assert_eq!(edges[0].destination, "Subscriptions");
    }

    #[test]
    fn grpc_new_client_stub_ts() {
        let code = r#"
const { OrderService } = grpc.loadPackageDefinition(loader.loadSync(protoPath, defaults));
const client: OrderServiceClient = new OrderService(addr, grpc.credentials.createInsecure());
"#;
        let edges = extract(code, "client.ts");
        assert_eq!(edges.len(), 1, "gRPC client should work in .ts files");
        assert_eq!(edges[0].role, MessageRole::Producer);
        assert_eq!(edges[0].destination, "OrderService");
    }
}
