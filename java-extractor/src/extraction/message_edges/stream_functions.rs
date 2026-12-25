//! Spring Cloud Stream in a source file: `StreamBridge.send(binding, ..)` and functional beans.
//!
//! Kafka stands for the broker, which is a deployment dependency: a destination is the name of a
//! topic or of an exchange, and both of its ends use the same broker.

use models::{
    CommunicationProtocol, MessageDestinationKind, MessageEdge, MessageRole, ParsedCallStatement,
    ir::project::Sited,
};
use tree_sitter::{Node, Tree};

use super::{clean_java_value, variable_types::DeclaredTypes};
use crate::{
    extraction::{enclosing_lookup::get_hashed_node_value, spring_values::value_placeholders},
    parsing::calls::split_receiver_and_name,
};

const BRIDGE: &[(&str, &str)] = &[("StreamBridge", "org.springframework.cloud.stream")];
const FUNCTIONS: &str = "java.util.function";
const SENDS: &[(&str, &str)] = &[
    ("Supplier", FUNCTIONS),
    ("Function", FUNCTIONS),
    ("BiFunction", FUNCTIONS),
];
const READS: &[(&str, &str)] = &[
    ("Consumer", FUNCTIONS),
    ("Function", FUNCTIONS),
    ("BiConsumer", FUNCTIONS),
    ("BiFunction", FUNCTIONS),
];

/// Marks, as handler, an edge whose topic is the name of a binding: only Pass 3 knows it.
pub(super) const BRIDGE_MARK: &str = "\"StreamBridge binding\"";

/// The `StreamBridge.send` calls of a file. Their topic is still the binding.
pub(super) fn sent_by_bridge(
    calls: &[ParsedCallStatement],
    tree: &Tree,
    code: &str,
    file_path: &str,
) -> Vec<Sited<MessageEdge>> {
    if !code.contains(BRIDGE[0].0) {
        return Vec::new();
    }
    let declared = DeclaredTypes::from_tree(tree.root_node(), code);
    let placeholders = value_placeholders(code);
    let is_send = |call: &&ParsedCallStatement| {
        let types = declared.receiver_types(&call.metadata);
        let is_bridge = |t: &&str| declared.names_one_of(t, BRIDGE);
        let method = split_receiver_and_name(&call.metadata.function_name).map(|(_, name)| name);
        method == Some("send") && types.iter().any(is_bridge)
    };
    let edge = |call: &ParsedCallStatement| {
        let binding = clean_java_value(&call.metadata.arguments.first()?.value);
        let name = binding.strip_prefix("this.").unwrap_or(&binding);
        let binding = placeholders.get(name).cloned().unwrap_or(binding);
        let edge = MessageEdge {
            destination: binding.clone(),
            topic: Some(binding),
            handler: Some(BRIDGE_MARK.to_string()),
            function_name: (call.metadata.enclosing_function_name.clone()).unwrap_or_default(),
            function_hash: (call.metadata.enclosing_function_hash.clone()).unwrap_or_default(),
            call_arguments: call.metadata.arguments.clone(),
            ..stream_edge(MessageRole::Producer, file_path)
        };
        Some(Sited::at(call, edge))
    };
    calls.iter().filter(is_send).filter_map(edge).collect()
}

/// An edge for each direction of each `@Bean` method that returns a function. It has no topic
/// yet: `stream_bindings` tells whether and where the function is bound.
pub(super) fn functional_beans(tree: &Tree, code: &str, file_path: &str) -> Vec<MessageEdge> {
    if !code.contains(FUNCTIONS) || !code.contains("@Bean") {
        return Vec::new();
    }
    let declared = DeclaredTypes::from_tree(tree.root_node(), code);
    let mut edges = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if node.kind() == "method_declaration" {
            edges.extend(bean_edges(node, &declared, code, file_path).unwrap_or_default());
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    edges
}

pub(super) fn is_unbound(edge: &MessageEdge) -> bool {
    edge.destination_kind == MessageDestinationKind::Topic && edge.topic.is_none()
}

fn bean_edges(
    method: Node,
    declared: &DeclaredTypes,
    code: &str,
    file_path: &str,
) -> Option<Vec<MessageEdge>> {
    let text = |field| Some(&code[method.child_by_field_name(field)?.byte_range()]);
    let (result, name) = (text("type")?, text("name")?);
    let bean = bean_name(method, code)?;
    let sends = declared.names_one_of(result, SENDS) && has_output(result);
    let reads = declared.names_one_of(result, READS);
    let parameters = statix::strings::normalize_whitespace(text("parameters")?);
    let roles = [
        (reads, MessageRole::Consumer),
        (sends, MessageRole::Producer),
    ];
    let roles = roles.into_iter().filter(|(has, _)| *has);
    let edge = |(_, role)| MessageEdge {
        destination: bean.to_string(),
        handler: (role == MessageRole::Consumer).then(|| name.to_string()),
        function_name: format!("{result} {name}{parameters}"),
        function_hash: get_hashed_node_value(method, code),
        ..stream_edge(role, file_path)
    };
    Some(roles.map(edge).collect())
}

/// Does the function type `result` give something? `Function<A, Consumer<B>>` has two inputs.
fn has_output(result: &str) -> bool {
    let Some((class, arguments)) = result.split_once('<') else {
        let class = result.rsplit('.').next();
        return !matches!(class, Some("Void" | "Consumer" | "BiConsumer"));
    };
    let arguments = arguments.trim_end().strip_suffix('>').unwrap_or(arguments);
    let arguments = statix::strings::split_at_top_level(arguments, &[','], &[('<', '>')]);
    match (class.trim().rsplit('.').next(), arguments.last()) {
        (Some("Consumer" | "BiConsumer"), _) => false,
        (Some("Function" | "BiFunction" | "Mono" | "Flux"), Some(last)) => has_output(last.trim()),
        _ => true,
    }
}

/// The name of the bean that `method` makes: its own without another one. `None` if it makes none
/// or if the name is no literal.
fn bean_name<'a>(method: Node, code: &'a str) -> Option<&'a str> {
    let text = |n: Node| &code[n.byte_range()];
    let modifiers = named_children(method)
        .into_iter()
        .find(|c| c.kind() == "modifiers")?;
    let is_bean = |a: &Node| {
        let name = a.child_by_field_name("name").map(text);
        name.is_some_and(|n| n.rsplit('.').next() == Some("Bean"))
    };
    let annotation = named_children(modifiers).into_iter().find(is_bean)?;
    let arguments = annotation.child_by_field_name("arguments");
    let mut arguments = arguments.into_iter().flat_map(named_children);
    let name = arguments.find_map(|a| match a.child_by_field_name("key") {
        Some(key) if !matches!(text(key), "name" | "value") => None,
        Some(_) => a.child_by_field_name("value"),
        None => Some(a),
    });
    let Some(name) = name else {
        return method.child_by_field_name("name").map(text);
    };
    // The other names of a list are aliases.
    let first = match name.kind() {
        "element_value_array_initializer" => *named_children(name).first()?,
        _ => name,
    };
    statix::strings::unquote(text(first))
}

fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

fn stream_edge(role: MessageRole, file_path: &str) -> MessageEdge {
    MessageEdge {
        protocol: CommunicationProtocol::Kafka,
        role,
        destination_kind: MessageDestinationKind::Topic,
        destination: String::new(),
        exchange: None,
        routing_key: None,
        queue: None,
        topic: None,
        handler: None,
        function_name: String::new(),
        function_hash: String::new(),
        call_arguments: Vec::new(),
        file_path: file_path.to_string(),
        unresolved: Vec::new(),
    }
}
