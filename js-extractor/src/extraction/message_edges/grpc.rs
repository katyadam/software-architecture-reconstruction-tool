use std::sync::OnceLock;

use models::{CommunicationProtocol, MessageDestinationKind, MessageEdge, MessageRole};
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

// ── Mali app.addService(protoPath, 'ServiceName', options) ────────────────
// Second argument is the service name as a string literal.
const MALI_ADD_SERVICE_QUERY: &str = r#"
(call_expression
  function: (member_expression
    property: (property_identifier) @method
    (#eq? @method "addService"))
  arguments: (arguments
    _
    [
      (string (string_fragment) @service_name)
      (template_string (string_fragment) @service_name)
    ])) @call
"#;

// ── Mali app.use('service', 'method', handler) ────────────────────────────
// When called with two string literals followed by a handler it registers a
// specific RPC method on a service.
const MALI_USE_QUERY: &str = r#"
(call_expression
  function: (member_expression
    property: (property_identifier) @method
    (#eq? @method "use"))
  arguments: (arguments
    [
      (string (string_fragment) @service)
      (template_string (string_fragment) @service)
    ]
    [
      (string (string_fragment) @rpc_method)
      (template_string (string_fragment) @rpc_method)
    ]
    _)) @call
"#;

// ── @grpc/grpc-js client: new ServiceStub(address, grpc.credentials.*()) ─
// Detects gRPC client creation by the distinctive `grpc.credentials.*` second
// argument pattern.  The constructor name is taken as the service name.
const GRPC_NEW_CLIENT_QUERY: &str = r#"
(new_expression
  constructor: (identifier) @service_name
  arguments: (arguments
    _
    (call_expression
      function: (member_expression
        object: (member_expression
          property: (property_identifier) @creds
          (#eq? @creds "credentials"))
        property: (property_identifier))))) @call
"#;

pub struct GrpcEdgesExtractor;

impl GrpcEdgesExtractor {
    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<MessageEdge> {
        let mut edges = Vec::new();
        edges.extend(self.extract_mali_add_service(code, tree, file_name));
        edges.extend(self.extract_mali_use(code, tree, file_name));
        edges.extend(self.extract_grpc_new_client(code, tree, file_name));
        edges
    }

    // ── app.addService(path, 'ServiceName', opts) → server registration ───

    fn extract_mali_add_service(
        &self,
        code: &str,
        tree: &Tree,
        file_name: &str,
    ) -> Vec<MessageEdge> {
        let query = Self::mali_add_service_query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut edges = Vec::new();

        while let Some(m) = matches.next() {
            let mut service_name = String::new();
            let mut call_node: Option<Node> = None;

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "service_name" => service_name = text.to_string(),
                    "call" => call_node = Some(capture.node),
                    _ => {}
                }
            }

            if service_name.is_empty() {
                continue;
            }

            let hash = call_node
                .map(|n| statix::strings::hash_text(&code[n.start_byte()..n.end_byte()]))
                .unwrap_or_default();

            edges.push(grpc_edge(
                MessageRole::Consumer,
                service_name,
                None,
                String::new(),
                hash,
                file_name,
            ));
        }

        edges
    }

    // ── app.use('service', 'method', handler) → server RPC handler ────────

    fn extract_mali_use(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<MessageEdge> {
        let query = Self::mali_use_query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut edges = Vec::new();

        while let Some(m) = matches.next() {
            let mut service = String::new();
            let mut rpc_method = String::new();
            let mut call_node: Option<Node> = None;

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "service" => service = text.to_string(),
                    "rpc_method" => rpc_method = text.to_string(),
                    "call" => call_node = Some(capture.node),
                    _ => {}
                }
            }

            if service.is_empty() {
                continue;
            }

            let hash = call_node
                .map(|n| statix::strings::hash_text(&code[n.start_byte()..n.end_byte()]))
                .unwrap_or_default();

            let destination = if rpc_method.is_empty() {
                service.clone()
            } else {
                format!("{}/{}", service, rpc_method)
            };

            edges.push(grpc_edge(
                MessageRole::Consumer,
                destination,
                Some(service),
                String::new(),
                hash,
                file_name,
            ));
        }

        edges
    }

    // ── new ServiceStub(addr, grpc.credentials.*()) → client stub ─────────

    fn extract_grpc_new_client(
        &self,
        code: &str,
        tree: &Tree,
        file_name: &str,
    ) -> Vec<MessageEdge> {
        let query = Self::grpc_new_client_query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut edges = Vec::new();

        while let Some(m) = matches.next() {
            let mut service_name = String::new();
            let mut call_node: Option<Node> = None;

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "service_name" => service_name = text.to_string(),
                    "call" => call_node = Some(capture.node),
                    _ => {}
                }
            }

            if service_name.is_empty() {
                continue;
            }

            let hash = call_node
                .map(|n| statix::strings::hash_text(&code[n.start_byte()..n.end_byte()]))
                .unwrap_or_default();

            edges.push(grpc_edge(
                MessageRole::Producer,
                service_name,
                None,
                String::new(),
                hash,
                file_name,
            ));
        }

        edges
    }

    // ── lazy query accessors ───────────────────────────────────────────────

    fn mali_add_service_query() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(&tree_sitter_javascript::LANGUAGE.into(), MALI_ADD_SERVICE_QUERY)
                .expect("Failed to compile Mali addService query")
        })
    }

    fn mali_use_query() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(&tree_sitter_javascript::LANGUAGE.into(), MALI_USE_QUERY)
                .expect("Failed to compile Mali use query")
        })
    }

    fn grpc_new_client_query() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(&tree_sitter_javascript::LANGUAGE.into(), GRPC_NEW_CLIENT_QUERY)
                .expect("Failed to compile gRPC new client query")
        })
    }
}

// ── helpers ────────────────────────────────────────────────────────────────

fn grpc_edge(
    role: MessageRole,
    destination: String,
    service: Option<String>,
    function_name: String,
    function_hash: String,
    file_name: &str,
) -> MessageEdge {
    MessageEdge {
        protocol: CommunicationProtocol::Grpc,
        role,
        destination_kind: MessageDestinationKind::GrpcService,
        destination,
        topic: None,
        exchange: service,
        routing_key: None,
        queue: None,
        handler: None,
        function_name,
        function_hash,
        call_arguments: vec![],
        file_path: file_name.to_string(),
    }
}
