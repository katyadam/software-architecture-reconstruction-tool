use std::sync::OnceLock;

use models::{CommunicationProtocol, MessageDestinationKind, MessageEdge, MessageRole};
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

// ── @RabbitSubscribe / @RabbitRPC ─────────────────────────────────────────
// Matches decorators with object argument; we extract exchange/routingKey/queue
// pairs from the object in Rust.
const RABBIT_DECORATOR_QUERY: &str = r#"
(decorator
  (call_expression
    function: (identifier) @decorator_name
    arguments: (arguments
      (object) @options_obj))) @decorator
"#;

// ── amqpConnection.publish(exchange, routingKey, payload) ─────────────────
// Matches the golevelup/nestjs-rabbitmq AmqpConnection publish call.
// Also incidentally matches amqplib channel.publish when both args are literals.
const AMQP_PUBLISH_QUERY: &str = r#"
(call_expression
  function: (member_expression
    property: (property_identifier) @method
    (#eq? @method "publish"))
  arguments: (arguments
    [
      (string (string_fragment) @exchange)
      (template_string (string_fragment) @exchange)
    ]
    [
      (string (string_fragment) @routing_key)
      (template_string (string_fragment) @routing_key)
    ]
    _)) @call
"#;

pub struct RabbitMqEdgesExtractor;

impl RabbitMqEdgesExtractor {
    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<MessageEdge> {
        let is_ts = file_name.ends_with(".ts") || file_name.ends_with(".tsx");
        let amqp_query = if is_ts {
            Self::amqp_publish_query_ts()
        } else {
            Self::amqp_publish_query()
        };
        let mut edges = Vec::new();
        if is_ts {
            edges.extend(self.extract_decorator_consumers(code, tree, file_name));
        }
        edges.extend(self.extract_amqp_publishers(code, tree, file_name, amqp_query));
        edges
    }

    // ── @RabbitSubscribe / @RabbitRPC → consumer edges ────────────────────

    fn extract_decorator_consumers(
        &self,
        code: &str,
        tree: &Tree,
        file_name: &str,
    ) -> Vec<MessageEdge> {
        let query = Self::decorator_query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut edges = Vec::new();

        while let Some(m) = matches.next() {
            let mut decorator_node: Option<Node> = None;
            let mut decorator_name = String::new();
            let mut options_obj_node: Option<Node> = None;

            for capture in m.captures {
                match query.capture_names()[capture.index as usize] {
                    "decorator" => decorator_node = Some(capture.node),
                    "decorator_name" => {
                        decorator_name =
                            code[capture.node.start_byte()..capture.node.end_byte()].to_string()
                    }
                    "options_obj" => options_obj_node = Some(capture.node),
                    _ => {}
                }
            }

            if !matches!(decorator_name.as_str(), "RabbitSubscribe" | "RabbitRPC") {
                continue;
            }

            let (Some(dnode), Some(obj_node)) = (decorator_node, options_obj_node) else {
                continue;
            };

            // Extract exchange, routingKey, queue from the object
            let props = extract_object_string_props(obj_node, code);
            let exchange = props.get("exchange").cloned().unwrap_or_default();
            let routing_key = props.get("routingKey").cloned().unwrap_or_default();
            let queue = props.get("queue").cloned().unwrap_or_default();

            if exchange.is_empty() && routing_key.is_empty() && queue.is_empty() {
                continue;
            }

            // Extract method name and hash
            // In tree-sitter-typescript-next, method decorators are siblings of
            // method_definition within class_body, not children.
            let method_node = match dnode.parent() {
                Some(p) if p.kind() == "class_body" => dnode
                    .next_named_sibling()
                    .filter(|s| s.kind() == "method_definition"),
                Some(p) if p.kind() == "method_definition" => Some(p),
                _ => None,
            };
            let (function_name, function_hash) = method_node
                .map(|md| method_name_and_hash(&md, code))
                .unwrap_or_default();

            // Destination is exchange/routingKey for ExchangeRoutingKey kind
            let destination = if routing_key.is_empty() {
                exchange.clone()
            } else {
                format!("{}/{}", exchange, routing_key)
            };

            edges.push(MessageEdge {
                protocol: CommunicationProtocol::RabbitMq,
                role: MessageRole::Consumer,
                destination_kind: MessageDestinationKind::ExchangeRoutingKey,
                destination,
                topic: None,
                exchange: Some(exchange).filter(|s| !s.is_empty()),
                routing_key: Some(routing_key).filter(|s| !s.is_empty()),
                queue: Some(queue).filter(|s| !s.is_empty()),
                handler: None,
                function_name,
                function_hash,
                call_arguments: vec![],
                file_path: file_name.to_string(),
            });
        }

        edges
    }

    // ── amqpConnection.publish(exchange, routingKey, payload) → producer ──

    fn extract_amqp_publishers(
        &self,
        code: &str,
        tree: &Tree,
        file_name: &str,
        query: &Query,
    ) -> Vec<MessageEdge> {
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut edges = Vec::new();

        while let Some(m) = matches.next() {
            let mut exchange = String::new();
            let mut routing_key = String::new();
            let mut call_node: Option<Node> = None;

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "exchange" => exchange = text.to_string(),
                    "routing_key" => routing_key = text.to_string(),
                    "call" => call_node = Some(capture.node),
                    _ => {}
                }
            }

            if exchange.is_empty() {
                continue;
            }

            let hash = call_node
                .map(|n| statix::strings::hash_text(&code[n.start_byte()..n.end_byte()]))
                .unwrap_or_default();

            let destination = if routing_key.is_empty() {
                exchange.clone()
            } else {
                format!("{}/{}", exchange, routing_key)
            };

            edges.push(MessageEdge {
                protocol: CommunicationProtocol::RabbitMq,
                role: MessageRole::Producer,
                destination_kind: MessageDestinationKind::ExchangeRoutingKey,
                destination,
                topic: None,
                exchange: Some(exchange).filter(|s| !s.is_empty()),
                routing_key: Some(routing_key).filter(|s| !s.is_empty()),
                queue: None,
                handler: None,
                function_name: String::new(),
                function_hash: hash,
                call_arguments: vec![],
                file_path: file_name.to_string(),
            });
        }

        edges
    }

    // JS and TS grammars embed different node-type IDs at compile time; a query
    // compiled for JS returns no matches on a TS-parsed tree and vice versa.
    // The decorator query is TS-only (decorators are a TS feature). The publish
    // query covers both JS and TS files so it has a _ts variant.

    fn decorator_query() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(
                &tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                RABBIT_DECORATOR_QUERY,
            )
            .expect("Failed to compile RabbitMQ decorator query")
        })
    }

    fn amqp_publish_query() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(&tree_sitter_javascript::LANGUAGE.into(), AMQP_PUBLISH_QUERY)
                .expect("Failed to compile AMQP publish query")
        })
    }

    fn amqp_publish_query_ts() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(
                &tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                AMQP_PUBLISH_QUERY,
            )
            .expect("Failed to compile AMQP publish query (TS)")
        })
    }
}

// ── helpers ────────────────────────────────────────────────────────────────

/// Extract all string-valued properties from an `object` node.
fn extract_object_string_props(
    obj_node: Node<'_>,
    code: &str,
) -> std::collections::HashMap<String, String> {
    let mut props = std::collections::HashMap::new();

    for i in 0..obj_node.named_child_count() {
        let Some(pair) = obj_node.named_child(i as u32) else {
            continue;
        };
        if pair.kind() != "pair" {
            continue;
        }

        let Some(key_node) = pair.child_by_field_name("key") else {
            continue;
        };
        let Some(val_node) = pair.child_by_field_name("value") else {
            continue;
        };

        let key = code[key_node.start_byte()..key_node.end_byte()].to_string();
        let value = extract_string_or_template(val_node, code);
        if let Some(v) = value {
            props.insert(key, v);
        }
    }

    props
}

/// Extract text from either a `string` or `template_string` node.
fn extract_string_or_template(node: Node<'_>, code: &str) -> Option<String> {
    if node.kind() == "string" || node.kind() == "template_string" {
        for i in 0..node.named_child_count() {
            if let Some(child) = node.named_child(i as u32) {
                if child.kind() == "string_fragment" {
                    return Some(code[child.start_byte()..child.end_byte()].to_string());
                }
            }
        }
    }
    None
}

fn method_name_and_hash(method_def: &Node<'_>, code: &str) -> (String, String) {
    let name = method_def
        .child_by_field_name("name")
        .map(|n| code[n.start_byte()..n.end_byte()].to_string())
        .unwrap_or_default();
    let hash = method_def
        .child_by_field_name("body")
        .map(|n| statix::strings::hash_text(&code[n.start_byte()..n.end_byte()]))
        .unwrap_or_default();
    (name, hash)
}
