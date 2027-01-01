use std::sync::OnceLock;

use models::{CommunicationProtocol, MessageDestinationKind, MessageEdge, MessageRole};
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

// ── @EventPattern / @MessagePattern ───────────────────────────────────────
// Matches NestJS Kafka consumer decorators on method definitions.
// The topic argument can be a regular string or a template literal.
const KAFKA_DECORATOR_QUERY: &str = r#"
(decorator
  (call_expression
    function: (identifier) @decorator_name
    arguments: (arguments
      [
        (string (string_fragment) @topic)
        (template_string (string_fragment) @topic)
      ]))) @decorator
"#;

// ── ClientKafka.emit(topic, payload) ──────────────────────────────────────
// Matches NestJS ClientKafka.emit() calls; first arg is the topic.
const KAFKA_EMIT_QUERY: &str = r#"
(call_expression
  function: (member_expression
    property: (property_identifier) @method
    (#eq? @method "emit"))
  arguments: (arguments
    [
      (string (string_fragment) @topic)
      (template_string (string_fragment) @topic)
    ]
    _)) @call
"#;

// ── producer.send({ topic: "…", messages: […] }) ──────────────────────────
// Matches kafkajs producer.send() calls with an object argument whose "topic"
// property is a string or template literal.
const KAFKAJS_PRODUCER_QUERY: &str = r#"
(call_expression
  function: (member_expression
    property: (property_identifier) @method
    (#eq? @method "send"))
  arguments: (arguments
    (object
      (pair
        key: (property_identifier) @key
        (#eq? @key "topic")
        value:
          [
            (string (string_fragment) @topic)
            (template_string (string_fragment) @topic)
          ])))) @call
"#;

// ── consumer.subscribe({ topic: "…" }) ────────────────────────────────────
const KAFKAJS_CONSUMER_QUERY: &str = r#"
(call_expression
  function: (member_expression
    property: (property_identifier) @method
    (#eq? @method "subscribe"))
  arguments: (arguments
    (object
      (pair
        key: (property_identifier) @key
        (#eq? @key "topic")
        value:
          [
            (string (string_fragment) @topic)
            (template_string (string_fragment) @topic)
          ])))) @call
"#;

const KAFKA_CONSUMER_DECORATORS: &[&str] = &["EventPattern", "MessagePattern"];

pub struct KafkaEdgesExtractor;

impl KafkaEdgesExtractor {
    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<MessageEdge> {
        let is_ts = file_name.ends_with(".ts") || file_name.ends_with(".tsx");
        let mut edges = Vec::new();
        if is_ts {
            edges.extend(self.extract_decorator_consumers(code, tree, file_name));
            edges.extend(self.extract_kafkajs_edges(
                code,
                tree,
                file_name,
                Self::emit_query_ts(),
                MessageRole::Producer,
            ));
            edges.extend(self.extract_kafkajs_edges(
                code,
                tree,
                file_name,
                Self::kafkajs_producer_query_ts(),
                MessageRole::Producer,
            ));
            edges.extend(self.extract_kafkajs_edges(
                code,
                tree,
                file_name,
                Self::kafkajs_consumer_query_ts(),
                MessageRole::Consumer,
            ));
        } else {
            edges.extend(self.extract_kafkajs_edges(
                code,
                tree,
                file_name,
                Self::emit_query(),
                MessageRole::Producer,
            ));
            edges.extend(self.extract_kafkajs_edges(
                code,
                tree,
                file_name,
                Self::kafkajs_producer_query(),
                MessageRole::Producer,
            ));
            edges.extend(self.extract_kafkajs_edges(
                code,
                tree,
                file_name,
                Self::kafkajs_consumer_query(),
                MessageRole::Consumer,
            ));
        }
        edges
    }

    // ── @EventPattern / @MessagePattern → consumer edges ─────────────────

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
            let mut topic = String::new();

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "decorator" => decorator_node = Some(capture.node),
                    "decorator_name" => decorator_name = text.to_string(),
                    "topic" => topic = text.to_string(),
                    _ => {}
                }
            }

            if !KAFKA_CONSUMER_DECORATORS.contains(&decorator_name.as_str()) || topic.is_empty() {
                continue;
            }

            let Some(dnode) = decorator_node else {
                continue;
            };
            // In tree-sitter-typescript-next, method decorators are siblings of
            // method_definition within class_body, not children of method_definition.
            let method_def = match dnode.parent() {
                Some(p) if p.kind() == "class_body" => match dnode.next_named_sibling() {
                    Some(s) if s.kind() == "method_definition" => s,
                    _ => continue,
                },
                Some(p) if p.kind() == "method_definition" => p,
                _ => continue,
            };

            let (function_name, function_hash) = method_name_and_hash(&method_def, code);

            edges.push(kafka_edge(
                MessageRole::Consumer,
                topic,
                function_name,
                function_hash,
                file_name,
            ));
        }

        edges
    }

    fn extract_kafkajs_edges(
        &self,
        code: &str,
        tree: &Tree,
        file_name: &str,
        query: &'static Query,
        role: MessageRole,
    ) -> Vec<MessageEdge> {
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut edges = Vec::new();

        while let Some(m) = matches.next() {
            let mut topic = String::new();
            let mut call_node: Option<Node> = None;

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "topic" => topic = text.to_string(),
                    "call" => call_node = Some(capture.node),
                    _ => {}
                }
            }

            if topic.is_empty() {
                continue;
            }

            let hash = call_node
                .map(|n| statix::strings::hash_text(&code[n.start_byte()..n.end_byte()]))
                .unwrap_or_default();

            edges.push(kafka_edge(
                role.clone(),
                topic,
                String::new(),
                hash,
                file_name,
            ));
        }

        edges
    }

    // ── Lazy query accessors ───────────────────────────────────────────────
    // JS and TS grammars embed different node-type IDs at compile time; a query
    // compiled for JS returns no matches on a TS-parsed tree and vice versa.
    // The decorator query is TS-only (decorators are a TS feature). The other
    // three patterns exist in both JS and TS files so each has a _ts variant.

    fn decorator_query() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(
                &tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                KAFKA_DECORATOR_QUERY,
            )
            .expect("Failed to compile Kafka decorator query")
        })
    }

    fn emit_query() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(&tree_sitter_javascript::LANGUAGE.into(), KAFKA_EMIT_QUERY)
                .expect("Failed to compile Kafka emit query")
        })
    }

    fn emit_query_ts() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(
                &tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                KAFKA_EMIT_QUERY,
            )
            .expect("Failed to compile Kafka emit query (TS)")
        })
    }

    fn kafkajs_producer_query() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(
                &tree_sitter_javascript::LANGUAGE.into(),
                KAFKAJS_PRODUCER_QUERY,
            )
            .expect("Failed to compile kafkajs producer query")
        })
    }

    fn kafkajs_producer_query_ts() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(
                &tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                KAFKAJS_PRODUCER_QUERY,
            )
            .expect("Failed to compile kafkajs producer query (TS)")
        })
    }

    fn kafkajs_consumer_query() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(
                &tree_sitter_javascript::LANGUAGE.into(),
                KAFKAJS_CONSUMER_QUERY,
            )
            .expect("Failed to compile kafkajs consumer query")
        })
    }

    fn kafkajs_consumer_query_ts() -> &'static Query {
        static Q: OnceLock<Query> = OnceLock::new();
        Q.get_or_init(|| {
            Query::new(
                &tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                KAFKAJS_CONSUMER_QUERY,
            )
            .expect("Failed to compile kafkajs consumer query (TS)")
        })
    }
}

// ── helpers ────────────────────────────────────────────────────────────────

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

fn kafka_edge(
    role: MessageRole,
    topic: String,
    function_name: String,
    function_hash: String,
    file_name: &str,
) -> MessageEdge {
    MessageEdge {
        protocol: CommunicationProtocol::Kafka,
        role,
        destination_kind: MessageDestinationKind::Topic,
        destination: topic.clone(),
        topic: Some(topic),
        exchange: None,
        routing_key: None,
        queue: None,
        handler: None,
        function_name,
        function_hash,
        call_arguments: vec![],
        file_path: file_name.to_string(),
    }
}
