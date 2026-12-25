//! RabbitMQ in Python: pika here, aio_pika in a module of its own.

mod aio_pika;
mod declared;

use models::{
    Argument, CallStatement, CommunicationProtocol, ExchangeType, MessageDestinationKind,
    MessageEdge, MessageRole,
    ir::project::{Sited, TypedFileRecord},
};
use statix::strings::unquote;

use self::declared::DeclaredObjects;
use super::clean_value;

const RABBITMQ_PUBLISH_METHOD: &str = "basic_publish";
const RABBITMQ_CONSUME_METHOD: &str = "basic_consume";
const RABBITMQ_QUEUE_DECLARE_METHOD: &str = "queue_declare";
const RABBITMQ_QUEUE_BIND_METHOD: &str = "queue_bind";
const RABBITMQ_EXCHANGE_DECLARE_METHOD: &str = "exchange_declare";
const METHOD_SEPARATOR: char = '.';
const DESTINATION_SEPARATOR: &str = ":";
const EXCHANGE_ARGUMENT: &str = "exchange";
const ROUTING_KEY_ARGUMENT: &str = "routing_key";
const QUEUE_ARGUMENT: &str = "queue";
const MESSAGE_CALLBACK_ARGUMENT: &str = "on_message_callback";
/// The second one until pika 1.0.
const EXCHANGE_TYPE_ARGUMENTS: &[&str] = &["exchange_type", "type"];

/// The RabbitMQ edges of `file`, with the declared names of its queue and exchange variables.
pub fn identify_message_edges(file: &TypedFileRecord) -> Vec<Sited<MessageEdge>> {
    let strategy = RabbitMqIdentificationStrategy::new();
    let uses_aio_pika = file.imports.iter().any(aio_pika::is_import);
    let is_candidate = |method: &str| {
        RabbitMqIdentificationStrategy::METHODS.contains(&method)
            || uses_aio_pika && aio_pika::METHODS.contains(&method)
    };
    let calls = file.call_statements.iter();
    let mut calls = calls
        .filter(|call| is_candidate(method_of(&call.metadata)))
        .peekable();
    if calls.peek().is_none() {
        return vec![];
    }
    let objects = DeclaredObjects::of(file, uses_aio_pika);
    let edges = calls.filter_map(|call| {
        let named = objects.with_names(call);
        let mut edge = match RabbitMqIdentificationStrategy::METHODS.contains(&method_of(&named)) {
            true => strategy.identify_message_edge(&named, &file.file_path),
            false => aio_pika::identify(&strategy, &named, &file.file_path, |receiver| {
                objects.at_call(receiver, call)
            }),
        }?;
        edge.call_arguments = call.metadata.arguments.clone();
        Some(Sited::at(call, edge))
    });
    edges.collect()
}

#[derive(Default)]
pub struct RabbitMqIdentificationStrategy;

impl RabbitMqIdentificationStrategy {
    const METHODS: &[&str] = &[
        RABBITMQ_PUBLISH_METHOD,
        RABBITMQ_CONSUME_METHOD,
        RABBITMQ_QUEUE_DECLARE_METHOD,
        RABBITMQ_QUEUE_BIND_METHOD,
        RABBITMQ_EXCHANGE_DECLARE_METHOD,
    ];

    /// Creates a RabbitMQ message-edge identification strategy.
    pub fn new() -> Self {
        Self {}
    }

    /// Identifies supported RabbitMQ calls by their method names.
    pub fn identify_message_edge(
        &self,
        call: &CallStatement,
        file_path: &str,
    ) -> Option<MessageEdge> {
        match method_of(call) {
            RABBITMQ_PUBLISH_METHOD => self.identify_publish(call, file_path),
            RABBITMQ_CONSUME_METHOD => self.identify_consume(call, file_path),
            RABBITMQ_QUEUE_DECLARE_METHOD => self.identify_queue_declare(call, file_path),
            RABBITMQ_QUEUE_BIND_METHOD => {
                let queue = argument(&call.arguments, &[QUEUE_ARGUMENT], 0).map(clean_value)?;
                self.binding(queue, EXCHANGE_ARGUMENT, 1, call, file_path)
            }
            RABBITMQ_EXCHANGE_DECLARE_METHOD => {
                self.exchange_declaration(EXCHANGE_ARGUMENT, call, file_path)
            }
            _ => None,
        }
    }

    /// Extracts an exchange and routing key from a publish call.
    fn identify_publish(&self, call: &CallStatement, file_path: &str) -> Option<MessageEdge> {
        let exchange = argument(&call.arguments, &[EXCHANGE_ARGUMENT], 0).map(clean_value);
        self.publication(exchange, call, file_path)
    }

    /// A message that `call`, with the routing key second, sends to `exchange`.
    fn publication(
        &self,
        exchange: Option<String>,
        call: &CallStatement,
        file_path: &str,
    ) -> Option<MessageEdge> {
        let exchange = exchange.filter(|v| !v.is_empty());
        let routing_key = argument(&call.arguments, &[ROUTING_KEY_ARGUMENT], 1).map(clean_value);
        let routing_key = routing_key.filter(|v| !v.is_empty());

        let is_default_exchange = exchange.is_none();
        let destination_kind = if is_default_exchange {
            MessageDestinationKind::Queue
        } else {
            MessageDestinationKind::ExchangeRoutingKey
        };

        let destination = match (&exchange, &routing_key) {
            (Some(exchange), Some(routing_key)) => {
                format!("{exchange}{DESTINATION_SEPARATOR}{routing_key}")
            }
            (Some(exchange), None) => exchange.clone(),
            (None, Some(routing_key)) => routing_key.clone(),
            (None, None) => return None,
        };

        Some(self.edge(
            MessageRole::Producer,
            destination_kind,
            destination,
            exchange,
            routing_key.clone(),
            routing_key.filter(|_| is_default_exchange),
            None,
            call,
            file_path,
        ))
    }

    /// Extracts the queue and callback from a consumer call.
    fn identify_consume(&self, call: &CallStatement, file_path: &str) -> Option<MessageEdge> {
        let queue = argument(&call.arguments, &[QUEUE_ARGUMENT], 0).map(clean_value)?;
        let handler = argument(&call.arguments, &[MESSAGE_CALLBACK_ARGUMENT], 1).map(clean_value);
        Some(self.consumption(queue, handler, call, file_path))
    }

    fn consumption(
        &self,
        queue: String,
        handler: Option<String>,
        call: &CallStatement,
        file_path: &str,
    ) -> MessageEdge {
        self.edge(
            MessageRole::Consumer,
            MessageDestinationKind::Queue,
            queue.clone(),
            None,
            None,
            Some(queue),
            handler,
            call,
            file_path,
        )
    }

    /// `queue` bound by `call`, which has the exchange at `index` and the routing key after it.
    fn binding(
        &self,
        queue: String,
        exchange: &str,
        index: usize,
        call: &CallStatement,
        file_path: &str,
    ) -> Option<MessageEdge> {
        let exchange = argument(&call.arguments, &[exchange], index).map(clean_value)?;
        let key = argument(&call.arguments, &[ROUTING_KEY_ARGUMENT], index + 1);
        // Both libraries send the name of the queue then.
        let default = Some(queue.clone()).filter(|queue| !queue.is_empty());
        let routing_key = key.filter(|key| *key != "None").map(clean_value);
        Some(self.edge(
            MessageRole::Binding,
            MessageDestinationKind::ExchangeRoutingKey,
            exchange.clone(),
            Some(exchange).filter(|exchange| !exchange.is_empty()),
            routing_key.or(default).filter(|key| !key.is_empty()),
            Some(queue),
            None,
            call,
            file_path,
        ))
    }

    /// The exchange that `call` declares, if its type is known.
    fn exchange_declaration(
        &self,
        parameter: &str,
        call: &CallStatement,
        file_path: &str,
    ) -> Option<MessageEdge> {
        let exchange = argument(&call.arguments, &[parameter], 0).map(clean_value)?;
        Some(self.edge(
            MessageRole::ExchangeDeclaration(exchange_type(&call.arguments)?),
            MessageDestinationKind::ExchangeRoutingKey,
            exchange.clone(),
            Some(exchange).filter(|exchange| !exchange.is_empty()),
            None,
            None,
            None,
            call,
            file_path,
        ))
    }

    /// Extracts the queue declared by a queue-declaration call.
    fn identify_queue_declare(&self, call: &CallStatement, file_path: &str) -> Option<MessageEdge> {
        let queue = argument(&call.arguments, &[QUEUE_ARGUMENT], 0).map(clean_value)?;

        Some(self.edge(
            MessageRole::QueueDeclaration,
            MessageDestinationKind::Queue,
            queue.clone(),
            None,
            None,
            Some(queue),
            None,
            call,
            file_path,
        ))
    }

    /// Builds a RabbitMQ message edge with call-site metadata.
    fn edge(
        &self,
        role: MessageRole,
        destination_kind: MessageDestinationKind,
        destination: String,
        exchange: Option<String>,
        routing_key: Option<String>,
        queue: Option<String>,
        handler: Option<String>,
        call: &CallStatement,
        file_path: &str,
    ) -> MessageEdge {
        MessageEdge {
            protocol: CommunicationProtocol::RabbitMq,
            role,
            destination_kind,
            destination,
            topic: None,
            exchange,
            routing_key,
            queue,
            handler,
            function_name: call.enclosing_function_name.clone().unwrap_or_default(),
            function_hash: call.enclosing_function_hash.clone().unwrap_or_default(),
            call_arguments: call.arguments.clone(),
            file_path: file_path.to_string(),
            unresolved: vec![],
        }
    }
}

fn method_of(call: &CallStatement) -> &str {
    let name = call.function_name.rsplit(METHOD_SEPARATOR).next();
    name.unwrap_or(&call.function_name)
}

/// The argument with one of `names`, else the one at `index` if that has no name.
fn argument<'a>(arguments: &'a [Argument], names: &[&str], index: usize) -> Option<&'a str> {
    let mut named = arguments.iter();
    named
        .find(|a| names.contains(&a.assigned_variable.as_str()))
        .or_else(|| {
            arguments
                .get(index)
                .filter(|a| a.assigned_variable.is_empty())
        })
        .map(|a| a.value.as_str())
}

/// The type in an exchange declaration: a literal or a member of `ExchangeType`; direct without
/// one, unless the call only checks that the exchange exists.
fn exchange_type(arguments: &[Argument]) -> Option<ExchangeType> {
    let Some(source) = argument(arguments, EXCHANGE_TYPE_ARGUMENTS, 1) else {
        // `**options` can hold a type.
        let is_open = |a: &Argument| {
            a.value.starts_with("**") || a.assigned_variable == "passive" && a.value != "False"
        };
        return (!arguments.iter().any(is_open)).then_some(ExchangeType::Direct);
    };
    let member = || {
        let (class, member) = source.trim_end_matches(".value").rsplit_once('.')?;
        class.ends_with("ExchangeType").then_some(member)
    };
    match unquote(source)
        .or_else(member)?
        .to_ascii_lowercase()
        .as_str()
    {
        "direct" => Some(ExchangeType::Direct),
        "fanout" => Some(ExchangeType::Fanout),
        "topic" => Some(ExchangeType::Topic),
        "headers" => Some(ExchangeType::Headers),
        _ => None,
    }
}
