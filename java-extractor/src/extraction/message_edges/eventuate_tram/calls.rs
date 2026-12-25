//! Calls of the publisher, the command producer and the builders, and publisher classes.

use models::{MessageEdge, MessageRole, ir::project::Sited};
use tree_sitter::Node;

use super::{ANY_SUBTYPE, CLASS, COMMAND, DOMAIN_EVENT, SourceFile, named_children};
use crate::{
    extraction::message_edges::variable_types::function_scope_hash,
    parsing::arguments::parse_call_arguments,
};

/// Base classes whose first type argument is the aggregate and whose last one is the event.
const PUBLISHER_CLASSES: &[&str] = &[
    "AbstractDomainEventPublisherForAggregateImpl",
    "AbstractAggregateDomainEventPublisher",
];
const BUILDERS: &[&str] = &[
    "DomainEventHandlersBuilder",
    "CommandHandlersBuilder",
    "SagaCommandHandlersBuilder",
    "CommandWithDestinationBuilder",
    "CommandEndpointBuilder",
];

type Edges = Vec<Sited<MessageEdge>>;

/// The edges of the call `node`, or of the builder chain that ends there.
pub(super) fn edges(node: Node, file: &SourceFile) -> Edges {
    match chain(node, file) {
        Some(steps) => builder(&steps, node, file),
        None => direct(node, file).unwrap_or_default(),
    }
}

/// `publisher.publish(aggregate, id, [headers,] events)`,
/// `producer.send(channel, [resource,] command, replyTo, headers)`.
fn direct(node: Node, file: &SourceFile) -> Option<Edges> {
    let method = file.text(node.child_by_field_name("name")?);
    let receiver = file.text(node.child_by_field_name("object")?);
    let arguments = named_children(node.child_by_field_name("arguments")?);
    let (class, messages, base) = match (method, arguments.len()) {
        ("publish", 3 | 4) => ("DomainEventPublisher", arguments.last()?, DOMAIN_EVENT),
        ("send", 4) | ("sendNotification", 3) => ("CommandProducer", &arguments[1], COMMAND),
        ("send", 5) => ("CommandProducer", &arguments[2], COMMAND),
        _ => return None,
    };
    let scope = function_scope_hash(node, file.code);
    let types = file.declared.variable_types(receiver, scope.as_deref());
    if !types.iter().any(|t| file.is_tram_type(t, class)) {
        return None;
    }
    let channel = file.channel(arguments[0]);
    let mut edges = producers(&channel, sent(*messages, base, file), node, file);
    // `replies` tells by the arguments that no saga sends this.
    let call_arguments = parse_call_arguments(node.child_by_field_name("arguments")?, file.code);
    for edge in &mut edges {
        edge.call_arguments = call_arguments.clone();
    }
    Some(edges)
}

fn producers(channel: &str, messages: Vec<String>, node: Node, file: &SourceFile) -> Edges {
    let messages = messages.into_iter();
    messages
        .map(|m| file.edge(MessageRole::Producer, (channel.to_string(), m), node))
        .collect()
}

/// The classes that `node`, a message or a list of messages, creates; any subtype of `base` if
/// something else can be in there.
fn sent(node: Node, base: &str, file: &SourceFile) -> Vec<String> {
    // Events come in a list, so `new ArrayList(events)` is no event.
    let is_list = base == DOMAIN_EVENT && node.kind() == "object_creation_expression";
    let known = created(node, file).filter(|_| !is_list);
    known.unwrap_or_else(|| vec![format!("{ANY_SUBTYPE}{base}{CLASS}")])
}

fn created(node: Node, file: &SourceFile) -> Option<Vec<String>> {
    match node.kind() {
        "identifier" => {
            let scope = function_scope_hash(node, file.code);
            let types = file
                .declared
                .variable_types(file.text(node), scope.as_deref());
            let types: Vec<_> = types.into_iter().map(item_type).collect();
            (!types.is_empty()).then_some(types)
        }
        "object_creation_expression" => {
            // An anonymous subclass has another name.
            if named_children(node)
                .iter()
                .any(|c| c.kind() == "class_body")
            {
                return None;
            }
            // `new ArrayList<>(events)`
            let class = node.child_by_field_name("type")?;
            let is_list = class.kind() == "generic_type";
            (!is_list).then(|| vec![format!("{}{CLASS}", file.text(class))])
        }
        "method_invocation" => {
            let method = file.text(node.child_by_field_name("name")?);
            let class = node.child_by_field_name("object").map(|n| file.text(n));
            let class = class.map(|c| c.rsplit('.').next().unwrap_or(c));
            let is_list = match method {
                "of" => matches!(class, Some("List" | "Set")),
                "asList" => matches!(class, Some("Arrays") | None),
                "singletonList" => matches!(class, Some("Collections") | None),
                _ => false,
            };
            if !is_list {
                return None;
            }
            let items = named_children(node.child_by_field_name("arguments")?);
            let items: Option<Vec<_>> = items.into_iter().map(|i| created(i, file)).collect();
            items.map(|i| i.concat()).filter(|i| !i.is_empty())
        }
        _ => None,
    }
}

/// `List<? extends X>` or `X` -> any subtype of `X`.
fn item_type(declared: &str) -> String {
    let item = match declared.trim_end_matches('>').rsplit_once('<') {
        Some((_, item)) => item.rsplit([',', ' ']).next().unwrap_or(item),
        None => declared,
    };
    format!("{ANY_SUBTYPE}{item}{CLASS}")
}

/// A call of a builder chain with its arguments.
type Step<'t> = (&'t str, Vec<Node<'t>>);

/// The calls of the builder chain that ends at `node`, first one first.
fn chain<'t>(node: Node<'t>, file: &SourceFile<'t>) -> Option<Vec<Step<'t>>> {
    let is_object = |parent: Node| parent.child_by_field_name("object") == Some(node);
    if node.parent().is_some_and(is_object) {
        return None;
    }
    let mut steps = Vec::new();
    let mut call = node;
    let root = loop {
        let name = file.text(call.child_by_field_name("name")?);
        let arguments = named_children(call.child_by_field_name("arguments")?);
        steps.push((name, arguments));
        match call.child_by_field_name("object") {
            Some(object) if object.kind() == "method_invocation" => call = object,
            object => break object,
        }
    };
    steps.reverse();
    let is_builder = match root {
        Some(root) => BUILDERS
            .iter()
            .any(|b| file.is_tram_type(file.text(root), b)),
        None => file
            .declared
            .static_import(steps[0].0, BUILDERS, super::PACKAGE),
    };
    is_builder.then_some(steps)
}

fn builder(steps: &[Step], node: Node, file: &SourceFile) -> Edges {
    let mut channel = None;
    let mut messages = Vec::new();
    let mut edges = Vec::new();
    for (method, arguments) in steps {
        let Some(first) = arguments.first() else {
            continue;
        };
        match *method {
            "forAggregateType" | "andForAggregateType" | "fromChannel" | "to" | "withChannel" => {
                channel = Some(file.channel(*first));
            }
            "send" => messages = sent(*first, COMMAND, file),
            "forCommand" => messages.push(file.text(*first).to_string()),
            m if m == "onEvent" || m == "onComplexMessage" || m.starts_with("onMessage") => {
                let class = file.text(*first).to_string();
                let Some(channel) = channel.clone().filter(|_| class.ends_with(CLASS)) else {
                    continue;
                };
                let mut edge = file.edge(MessageRole::Consumer, (channel, class), node);
                edge.handler = arguments.get(1).and_then(|h| own_method(*h, file));
                edges.push(edge);
            }
            _ => {}
        }
    }
    if let Some(channel) = channel {
        messages.retain(|m| m.ends_with(CLASS));
        edges.extend(producers(&channel, messages, node, file));
    }
    edges
}

/// `this::handle` -> `handle`.
fn own_method(handler: Node, file: &SourceFile) -> Option<String> {
    let method = file.text(handler).strip_prefix("this::")?;
    Some(method.trim().to_string())
}

/// `class P extends AbstractDomainEventPublisherForAggregateImpl<Customer, Long, CustomerEvent>`.
pub(super) fn publisher_class(node: Node, file: &SourceFile) -> Option<Sited<MessageEdge>> {
    let superclass = named_children(node.child_by_field_name("superclass")?);
    let [name, arguments] = named_children(*superclass.first()?)[..] else {
        return None;
    };
    let is_publisher = |class: &&str| file.is_tram_type(file.text(name), class);
    if arguments.kind() != "type_arguments" || !PUBLISHER_CLASSES.iter().any(is_publisher) {
        return None;
    }
    let arguments = named_children(arguments);
    let class = |node: &Node| format!("{}{CLASS}", file.text(*node));
    let channel = class(arguments.first()?);
    let event = format!("{ANY_SUBTYPE}{}", class(arguments.last()?));
    let mut edge = file.edge(MessageRole::Producer, (channel, event), node);
    edge.function_name = file.text(node.child_by_field_name("name")?).to_string();
    Some(edge)
}
