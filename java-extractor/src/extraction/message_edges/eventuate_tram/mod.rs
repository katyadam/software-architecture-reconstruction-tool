//! Eventuate Tram: domain events, commands and saga replies.
//!
//! Pass 1 finds the edges of a file. Their topic is the channel. Their routing key is the class
//! of the message as written: `X.class`, or `? extends X.class` if only a base type is known.
//! `delivery` and `replies` need all files.

mod calls;
pub(super) mod delivery;
mod handlers;
mod replies;

use std::collections::HashMap;

use models::{
    CommunicationProtocol, MessageDestinationKind, MessageEdge, MessageRole,
    ir::project::{Sited, TypedFileRecord},
};
use tree_sitter::{Node, Tree};

use super::{clean_java_value, variable_types::DeclaredTypes};
use crate::extraction::{
    enclosing_lookup::{get_enclosing_node_by_kind, get_hashed_node_value},
    spring_values::value_placeholders,
    type_imports::TypeIndex,
};

const PACKAGE: &str = "io.eventuate.tram";
const CLASS: &str = ".class";
const ANY_SUBTYPE: &str = "? extends ";
const DOMAIN_EVENT: &str = "io.eventuate.tram.events.common.DomainEvent";
const COMMAND: &str = "io.eventuate.tram.commands.common.Command";
const SAGAS: &[&str] = &[
    "io.eventuate.tram.sagas.simpledsl.SimpleSaga",
    "io.eventuate.tram.sagas.orchestration.Saga",
];

/// The edges that `file_path` declares, before `resolve`.
pub(super) fn identify(tree: &Tree, code: &str, file_path: &str) -> Vec<Sited<MessageEdge>> {
    if !code.contains(PACKAGE) {
        return Vec::new();
    }
    let file = SourceFile {
        code,
        file_path,
        declared: DeclaredTypes::from_tree(tree.root_node(), code),
        placeholders: value_placeholders(code),
    };
    let mut edges = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "method_invocation" => edges.extend(calls::edges(node, &file)),
            "method_declaration" => edges.extend(handlers::annotated(node, &file)),
            "class_declaration" => edges.extend(calls::publisher_class(node, &file)),
            _ => {}
        }
        // Reversed, so that the edges are in the order of the file.
        let mut cursor = node.walk();
        let children: Vec<Node> = node.named_children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    edges
}

/// The new edges of each file in `files`, instead of those that `identify` found: with class names
/// and the classes that are sent. `None` for a file without such edges.
pub(crate) fn resolve(
    files: &[TypedFileRecord],
    index: &TypeIndex,
) -> Vec<Option<Vec<Sited<MessageEdge>>>> {
    let is_ours = |f: &TypedFileRecord| f.raw_message_edges.iter().any(|e| is_unresolved(e));
    if !files.iter().any(is_ours) {
        return files.iter().map(|_| None).collect();
    }
    let mut resolved = delivery::resolve(files, index);
    for (at, reply) in replies::replies(files, index, &resolved) {
        resolved[at].push(reply.into());
    }
    let edges = resolved.into_iter().zip(files);
    edges
        .map(|(new, file)| {
            let others = file.raw_message_edges.iter().filter(|e| !is_unresolved(e));
            (!new.is_empty()).then(|| others.cloned().chain(new).collect())
        })
        .collect()
}

/// Is `edge` one of `identify`? No other edge has a class literal as routing key.
fn is_unresolved(edge: &MessageEdge) -> bool {
    edge.destination_kind == MessageDestinationKind::Topic
        && edge
            .routing_key
            .as_ref()
            .is_some_and(|k| k.ends_with(CLASS))
}

struct SourceFile<'a> {
    code: &'a str,
    file_path: &'a str,
    declared: DeclaredTypes,
    placeholders: HashMap<String, String>,
}

impl<'a> SourceFile<'a> {
    fn text(&self, node: Node) -> &'a str {
        &self.code[node.byte_range()]
    }

    /// Does `name` denote the class `simple` of the framework here?
    fn is_tram_type(&self, name: &str, simple: &str) -> bool {
        self.declared.names_one_of(name, &[(simple, PACKAGE)])
    }

    /// The source of a channel; one given as class is the class literal.
    fn channel(&self, node: Node) -> String {
        let text = self.text(node);
        let class = text.strip_suffix(".getName()").unwrap_or(text);
        if class.ends_with(CLASS) {
            return class.to_string();
        }
        let source = clean_java_value(text);
        let name = source.strip_prefix("this.").unwrap_or(&source);
        self.placeholders.get(name).cloned().unwrap_or(source)
    }

    /// An edge at `node` for messages of the class `message`, see the module.
    fn edge(
        &self,
        role: MessageRole,
        (channel, message): (String, String),
        node: Node,
    ) -> Sited<MessageEdge> {
        let function = ["method_declaration", "constructor_declaration"]
            .iter()
            .find_map(|kind| get_enclosing_node_by_kind(node, kind));
        let start = function.map_or(0, |f| f.start_byte());
        // The name of a field with an initializer.
        let field = || get_enclosing_node_by_kind(node, "variable_declarator");
        let field = || field()?.child_by_field_name("name").map(|n| self.text(n));
        let name = match function {
            Some(function) => self.header(function),
            None => field().unwrap_or_default().to_string(),
        };
        let edge = MessageEdge {
            function_name: name,
            function_hash: function.map_or(String::new(), |f| get_hashed_node_value(f, self.code)),
            ..kafka_edge(role, channel, Some(message), self.file_path)
        };
        Sited {
            item: edge,
            offset: Some((node.start_byte() - start) as u32),
        }
    }

    /// `ReturnType name(parameters)`, as calls name their enclosing function.
    fn header(&self, function: Node) -> String {
        let field = |name| function.child_by_field_name(name).map(|n| self.text(n));
        let result = field("type").map_or(String::new(), |t| format!("{t} "));
        let name = field("name").unwrap_or_default();
        format!("{result}{name}{}", field("parameters").unwrap_or_default())
    }
}

/// Kafka is the default broker of the framework; the topic is the channel. Both ends of a channel
/// use the same broker, so the links do not depend on it.
fn kafka_edge(
    role: MessageRole,
    channel: String,
    message: Option<String>,
    file_path: &str,
) -> MessageEdge {
    MessageEdge {
        protocol: CommunicationProtocol::Kafka,
        role,
        destination_kind: MessageDestinationKind::Topic,
        destination: channel.clone(),
        exchange: None,
        routing_key: message,
        queue: None,
        topic: Some(channel),
        handler: None,
        function_name: String::new(),
        function_hash: String::new(),
        call_arguments: Vec::new(),
        file_path: file_path.to_string(),
        unresolved: Vec::new(),
    }
}

pub(super) fn named_children<'t>(node: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    let children = node.named_children(&mut cursor);
    children.filter(|c| !c.is_extra()).collect()
}
