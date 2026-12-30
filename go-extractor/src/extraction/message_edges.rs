use std::collections::HashMap;

use models::{
    CallStatement, CommunicationProtocol, MessageDestinationKind, MessageEdge, MessageRole,
};

use super::{
    rabbitmq::{identify_exchange_declaration, queue_source},
    source_form::{evaluate_to_source, literal_content},
};

const DESTINATION_SEPARATOR: &str = ":";

/// Dispatches a Go call to the corresponding RabbitMQ edge recognizer.
pub(super) fn identify_message_edge(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
) -> Option<MessageEdge> {
    let method = call.function_name.split('.').next_back()?;
    match method {
        "PublishWithContext" | "PublishWithDeferredConfirmWithContext" => {
            identify_publish(call, file_path, scope)
        }
        "Publish" | "PublishWithDeferredConfirm" => {
            identify_publish_without_context(call, file_path, scope)
        }
        "QueueBind" => identify_binding(call, file_path, scope),
        "Consume" => identify_consume(call, 0, file_path, scope),
        "ConsumeWithContext" => identify_consume(call, 1, file_path, scope),
        "QueueDeclare" => identify_queue_declaration(call, file_path, scope),
        "ExchangeDeclare" | "ExchangeDeclarePassive" => {
            identify_exchange_declaration(call, file_path, scope)
        }
        _ => None,
    }
}

/// Identifies RabbitMQ edges declared through the library's fluent configuration builder.
pub(super) fn identify_configuration_builder_edges(
    call: &CallStatement,
    file_path: &str,
) -> Vec<MessageEdge> {
    let mut edges = Vec::new();
    for message_name in fluent_builder_message_names(call, "AddProducer") {
        edges.extend(
            build_publish_edge(call, file_path, message_name.clone(), message_name).into_iter(),
        );
    }
    for message_name in fluent_builder_message_names(call, "AddConsumer") {
        edges.push(edge(
            call,
            file_path,
            MessageRole::Binding,
            MessageDestinationKind::ExchangeRoutingKey,
            format!(
                "{0}{DESTINATION_SEPARATOR}{0}",
                literal_content(&message_name)
            ),
            Some(message_name.clone()),
            Some(message_name.clone()),
            Some(message_name.clone()),
        ));
        edges.push(edge(
            call,
            file_path,
            MessageRole::Consumer,
            MessageDestinationKind::Queue,
            literal_content(&message_name).to_string(),
            None,
            None,
            Some(message_name),
        ));
    }
    if let Some(message_name) = fluent_publish_message_name(call) {
        edges.extend(
            build_publish_edge(call, file_path, message_name.clone(), message_name).into_iter(),
        );
    }
    edges
}

/// Resolves the library's `RabbitmqProducer.PublishMessage` event constructor convention.
fn fluent_publish_message_name(call: &CallStatement) -> Option<String> {
    if !call
        .function_name
        .to_ascii_lowercase()
        .contains("rabbitmqproducer.publishmessage")
    {
        return None;
    }
    let constructor = call.arguments.get(1)?.value.rsplit('.').next()?;
    let constructor = constructor.split('(').next()?.trim_start_matches("New");
    pascal_to_snake(constructor)
}

/// Extracts message struct literals from a flattened chain of builder method calls.
fn fluent_builder_message_names(call: &CallStatement, method: &str) -> Vec<String> {
    let marker = format!("{method}(");
    let mut names = call
        .function_name
        .match_indices(&marker)
        .filter_map(|(index, _)| {
            let argument = &call.function_name[index + marker.len()..];
            argument.split('{').next().and_then(fluent_message_name)
        })
        .collect::<Vec<_>>();
    if call.function_name.rsplit('.').next().map(str::trim) == Some(method)
        && let Some(name) = call
            .arguments
            .first()
            .and_then(|argument| fluent_message_name(&argument.value))
        && !names.contains(&name)
    {
        names.push(name);
    }
    names
}

/// Converts the builder's event struct literal into its default RabbitMQ destination name.
fn fluent_message_name(raw: &str) -> Option<String> {
    let type_name = raw
        .trim()
        .trim_start_matches('&')
        .split('{')
        .next()?
        .trim()
        .rsplit(|character: char| character.is_whitespace() || character == '(')
        .next()?
        .rsplit('.')
        .next()?
        .trim();
    if type_name.is_empty() {
        return None;
    }
    pascal_to_snake(type_name)
}

/// Converts a Go event type name into the library's default RabbitMQ destination name, quoted
/// as the value it is.
fn pascal_to_snake(type_name: &str) -> Option<String> {
    if type_name.is_empty() {
        return None;
    }
    let mut result = String::new();
    for (index, character) in type_name.chars().enumerate() {
        if character.is_ascii_uppercase() {
            if index > 0 {
                result.push('_');
            }
            result.push(character.to_ascii_lowercase());
        } else {
            result.push(character);
        }
    }
    Some(format!("\"{result}\""))
}

/// Identifies `Channel.Publish` calls that do not take a context argument.
fn identify_publish_without_context(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
) -> Option<MessageEdge> {
    let exchange = evaluate_to_source(&call.arguments.first()?.value, scope);
    let routing_key = evaluate_to_source(&call.arguments.get(1)?.value, scope);
    build_publish_edge(call, file_path, exchange, routing_key)
}

/// Identifies `Channel.PublishWithContext` calls.
fn identify_publish(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
) -> Option<MessageEdge> {
    let exchange = evaluate_to_source(&call.arguments.get(1)?.value, scope);
    let routing_key = evaluate_to_source(&call.arguments.get(2)?.value, scope);
    build_publish_edge(call, file_path, exchange, routing_key)
}

/// Builds a producer edge using the resolved exchange and routing key.
fn build_publish_edge(
    call: &CallStatement,
    file_path: &str,
    exchange: String,
    routing_key: String,
) -> Option<MessageEdge> {
    if exchange.is_empty() && routing_key.is_empty() {
        return None;
    }

    let destination_kind = if exchange.is_empty() {
        MessageDestinationKind::Queue
    } else {
        MessageDestinationKind::ExchangeRoutingKey
    };
    let destination = if exchange.is_empty() {
        routing_key.clone()
    } else if routing_key.is_empty() {
        exchange.clone()
    } else {
        format!(
            "{}{DESTINATION_SEPARATOR}{}",
            literal_content(&exchange),
            literal_content(&routing_key)
        )
    };

    Some(edge(
        call,
        file_path,
        MessageRole::Producer,
        destination_kind,
        destination,
        non_empty(exchange),
        non_empty(routing_key.clone()),
        non_empty(routing_key),
    ))
}

/// Identifies `Channel.QueueBind` declarations as exchange-routing-key bindings.
fn identify_binding(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
) -> Option<MessageEdge> {
    let queue = queue_source(&call.arguments.first()?.value, scope);
    let routing_key = evaluate_to_source(&call.arguments.get(1)?.value, scope);
    let exchange = evaluate_to_source(&call.arguments.get(2)?.value, scope);
    if exchange.is_empty() && routing_key.is_empty() && queue.is_empty() {
        return None;
    }

    let destination_kind = if exchange.is_empty() {
        MessageDestinationKind::Queue
    } else {
        MessageDestinationKind::ExchangeRoutingKey
    };
    let destination = if exchange.is_empty() {
        queue.clone()
    } else if routing_key.is_empty() {
        exchange.clone()
    } else {
        format!(
            "{}{DESTINATION_SEPARATOR}{}",
            literal_content(&exchange),
            literal_content(&routing_key)
        )
    };

    Some(edge(
        call,
        file_path,
        MessageRole::Binding,
        destination_kind,
        destination,
        non_empty(exchange),
        non_empty(routing_key),
        non_empty(queue),
    ))
}

/// Identifies `Channel.Consume` calls as queue consumers, with the queue at `queue_index`.
fn identify_consume(
    call: &CallStatement,
    queue_index: usize,
    file_path: &str,
    scope: &HashMap<String, String>,
) -> Option<MessageEdge> {
    let queue = queue_source(&call.arguments.get(queue_index)?.value, scope);
    if queue.is_empty() {
        return None;
    }

    Some(edge(
        call,
        file_path,
        MessageRole::Consumer,
        MessageDestinationKind::Queue,
        queue.clone(),
        None,
        None,
        Some(queue),
    ))
}

/// Identifies `Channel.QueueDeclare` calls as queue declarations.
fn identify_queue_declaration(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
) -> Option<MessageEdge> {
    let queue = evaluate_to_source(&call.arguments.first()?.value, scope);
    if queue.is_empty() {
        return None;
    }
    Some(edge(
        call,
        file_path,
        MessageRole::QueueDeclaration,
        MessageDestinationKind::Queue,
        queue.clone(),
        None,
        None,
        Some(queue),
    ))
}

/// Builds a RabbitMQ message edge with the originating call metadata.
pub(super) fn edge(
    call: &CallStatement,
    file_path: &str,
    role: MessageRole,
    destination_kind: MessageDestinationKind,
    destination: String,
    exchange: Option<String>,
    routing_key: Option<String>,
    queue: Option<String>,
) -> MessageEdge {
    MessageEdge {
        protocol: CommunicationProtocol::RabbitMq,
        role,
        destination_kind,
        destination: literal_content(&destination).to_string(),
        exchange,
        routing_key,
        queue,
        topic: None,
        handler: None,
        function_name: call.enclosing_function_name.clone().unwrap_or_default(),
        function_hash: call.enclosing_function_hash.clone().unwrap_or_default(),
        call_arguments: call.arguments.clone(),
        file_path: file_path.to_string(),
        unresolved: vec![],
    }
}

/// Converts an empty transport field into `None`.
pub(super) fn non_empty(value: String) -> Option<String> {
    if value.is_empty() { None } else { Some(value) }
}
