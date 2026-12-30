use std::collections::HashMap;

use models::{CallStatement, MessageEdge, ParsedCallStatement, ir::project::TypedFileRecord};

use super::{
    grpc_message_edges, kafka_message_edges, message_edges,
    source_form::{merged_source_bindings, source_call},
};

const TOPOLOGY_METHODS: &[&str] = &[
    "QueueBind",
    "QueueDeclare",
    "QueueDeclarePassive",
    "ExchangeDeclare",
    "ExchangeDeclarePassive",
];

pub(super) struct MessageEdgeContext<'a> {
    pub call: &'a CallStatement,
    /// `call` with arguments in source form.
    pub source_call: CallStatement,
    pub file_path: &'a str,
    pub scope: HashMap<String, String>,
    pub is_kafka_file: bool,
    pub is_rabbitmq_file: bool,
    /// The file declares or binds queues or exchanges, also without an AMQP import: the
    /// channel may come from another package.
    pub has_rabbitmq_topology: bool,
    pub is_grpc_file: bool,
}

/// Identifies message edges for one transport family from a Go call statement.
pub(super) trait MessageEdgeIdentificationStrategy: Sync {
    /// Returns every edge recognized for the call context.
    fn identify(&self, ctx: &MessageEdgeContext<'_>) -> Vec<MessageEdge>;
}

struct RabbitMqStrategy;
struct RabbitMqConfigurationBuilderStrategy;
struct KafkaStrategy;
struct GrpcStrategy;

static RABBIT_MQ: RabbitMqStrategy = RabbitMqStrategy;
static RABBIT_MQ_CONFIGURATION_BUILDER: RabbitMqConfigurationBuilderStrategy =
    RabbitMqConfigurationBuilderStrategy;
static KAFKA: KafkaStrategy = KafkaStrategy;
static GRPC: GrpcStrategy = GrpcStrategy;
static STRATEGIES: &[&dyn MessageEdgeIdentificationStrategy] =
    &[&RABBIT_MQ, &RABBIT_MQ_CONFIGURATION_BUILDER, &KAFKA, &GRPC];

/// Builds call context and runs every transport-specific identification strategy.
pub(super) fn identify_message_edges(
    file: &TypedFileRecord,
    parsed: &ParsedCallStatement,
) -> Vec<MessageEdge> {
    let call = &parsed.metadata;
    let scope = call
        .enclosing_function_name
        .as_ref()
        .map(|name| models::Scope::Function(name.clone()))
        .unwrap_or(models::Scope::Global);
    let ctx = MessageEdgeContext {
        call,
        file_path: &file.file_path,
        source_call: source_call(parsed),
        scope: merged_source_bindings(&file.assignments, &scope),
        is_kafka_file: file.imports.iter().any(|import| {
            let module = import.orig_module.to_ascii_lowercase();
            module.contains("kafka") || module.contains("sarama")
        }),
        is_rabbitmq_file: file.imports.iter().any(|import| {
            let module = import.orig_module.to_ascii_lowercase();
            module.contains("rabbitmq") || module.contains("amqp")
        }),
        has_rabbitmq_topology: has_rabbitmq_topology(file),
        is_grpc_file: file.imports.iter().any(|import| {
            import
                .orig_module
                .to_ascii_lowercase()
                .contains("google.golang.org/grpc")
        }),
    };
    STRATEGIES
        .iter()
        .flat_map(|strategy| strategy.identify(&ctx))
        .map(|edge| MessageEdge {
            call_arguments: call.arguments.clone(),
            ..edge
        })
        .collect()
}

fn has_rabbitmq_topology(file: &TypedFileRecord) -> bool {
    let mut calls = file.call_statements.iter();
    calls.any(|call| {
        let method = call.metadata.function_name.rsplit('.').next();
        method.is_some_and(|method| TOPOLOGY_METHODS.contains(&method))
    })
}

impl MessageEdgeIdentificationStrategy for RabbitMqStrategy {
    /// Delegates a call to the RabbitMQ edge recognizer.
    fn identify(&self, ctx: &MessageEdgeContext<'_>) -> Vec<MessageEdge> {
        let method = ctx.call.function_name.rsplit('.').next();
        // Queue declarations and bindings are specific to AMQP. Publish and
        // Consume overlap with other transports, so require one of them or an AMQP import.
        let is_shared = |method: &str| {
            method.starts_with("Publish") || matches!(method, "Consume" | "ConsumeWithContext")
        };
        if !ctx.is_rabbitmq_file && !ctx.has_rabbitmq_topology && method.is_some_and(is_shared) {
            return Vec::new();
        }
        message_edges::identify_message_edge(&ctx.source_call, ctx.file_path, &ctx.scope)
            .into_iter()
            .collect()
    }
}

impl MessageEdgeIdentificationStrategy for RabbitMqConfigurationBuilderStrategy {
    /// Recognizes the food-delivery RabbitMQ configuration builder contract.
    fn identify(&self, ctx: &MessageEdgeContext<'_>) -> Vec<MessageEdge> {
        let is_library_producer = ctx
            .call
            .function_name
            .to_ascii_lowercase()
            .contains("rabbitmqproducer.publishmessage");
        if !ctx.is_rabbitmq_file && !is_library_producer {
            return Vec::new();
        }
        message_edges::identify_configuration_builder_edges(ctx.call, ctx.file_path)
    }
}

impl MessageEdgeIdentificationStrategy for KafkaStrategy {
    /// Delegates a call to the Kafka edge recognizer with import provenance.
    fn identify(&self, ctx: &MessageEdgeContext<'_>) -> Vec<MessageEdge> {
        kafka_message_edges::identify_message_edges(
            &ctx.source_call,
            ctx.file_path,
            &ctx.scope,
            ctx.is_kafka_file,
        )
    }
}

impl MessageEdgeIdentificationStrategy for GrpcStrategy {
    /// Recognizes Go's generated-client construction, RPC invocation, and server registration APIs.
    fn identify(&self, ctx: &MessageEdgeContext<'_>) -> Vec<MessageEdge> {
        grpc_message_edges::identify_message_edges(
            ctx.call,
            ctx.file_path,
            &ctx.scope,
            ctx.is_grpc_file,
        )
    }
}
