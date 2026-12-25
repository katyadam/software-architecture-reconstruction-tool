use std::collections::HashMap;

use models::{
    CallStatement, CommunicationProtocol, MessageDestinationKind, MessageEdge, MessageRole,
};

use statix::strings::unquote;

use super::source_form::{bound_source, evaluate_to_source, literal_content, string_literals};

const PRODUCER_METHODS: &[&str] = &["WriteMessages", "Produce", "ProduceSync", "SendMessage"];
/// Starts the fields of a composite literal.
pub(super) const FIELDS: char = '{';
const CONSUMER_METHODS: &[&str] = &["Subscribe", "SubscribeTopics"];

/// Dispatches a Go call to the supported Kafka producer or consumer recognizer.
pub(super) fn identify_message_edges(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
    is_kafka_file: bool,
) -> Vec<MessageEdge> {
    let Some(method) = call.function_name.rsplit('.').next() else {
        return Vec::new();
    };

    match method {
        method if PRODUCER_METHODS.contains(&method) => {
            producer_from_record(call, file_path, scope)
        }
        // `Writer`: the literal `kafka.Writer{Topic: ..}`.
        "NewWriter" | "Writer" if method != "Writer" || is_kafka_file && is_literal(call) => {
            edges_from_config(MessageRole::Producer, call, file_path, scope)
        }
        // Sarama's async producer sends a ProducerMessage into Input().
        "Input" if is_kafka_file => producer_from_record(call, file_path, scope),
        method if CONSUMER_METHODS.contains(&method) => {
            // Other buses have these methods too: one word is no sign of Kafka there.
            let is_topic = is_kafka_file && is_name_or_list(call, 0, scope);
            consumer_topics(call, file_path, scope, 0, is_topic)
        }
        "NewReader" => edges_from_config(MessageRole::Consumer, call, file_path, scope),
        "ConsumePartition" => consumer_topics(call, file_path, scope, 0, is_kafka_file),
        // Sarama ConsumerGroup.Consume(ctx, []string{"topic"}, handler).
        "Consume" if is_kafka_file && call.arguments.len() > 1 => {
            consumer_from_argument(call, file_path, scope, 1)
        }
        // franz-go uses SeedTopics to configure the topics consumed by a client.
        "SeedTopics" => consumer_from_argument(call, file_path, scope, 0),
        // Application wrappers commonly expose the Kafka topic as the third
        // Producer argument and the first Consumer argument.
        "Producer" if is_kafka_file && call.arguments.len() > 2 => {
            producer_from_argument(call, file_path, scope, 2)
        }
        "Consumer" if is_kafka_file => consumer_from_argument(call, file_path, scope, 0),
        // Shared Kafka helper: Publish(key, payload, event_type, topic).
        "Publish" if is_kafka_file && call.arguments.len() > 3 => {
            producer_from_argument(call, file_path, scope, 3)
        }
        // Shared Kafka helper consumer registration methods accept the topic first.
        "RegisterConsumer" | "CreatePartitionConsumer" if is_kafka_file => {
            consumer_from_argument(call, file_path, scope, 0)
        }
        _ => Vec::new(),
    }
}

/// Creates producer edges from a wrapper method's topic argument.
fn producer_from_argument(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
    index: usize,
) -> Vec<MessageEdge> {
    let is_topic = is_name_or_list(call, index, scope);
    call.arguments
        .get(index)
        .into_iter()
        .flat_map(|argument| topics_from_field_or_literals(&argument.value, scope, is_topic))
        .map(|topic| edge(MessageRole::Producer, topic, call, file_path))
        .collect()
}

/// Creates producer edges from inline Kafka message records.
fn producer_from_record(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
) -> Vec<MessageEdge> {
    call.arguments
        .iter()
        // Producer APIs may take a context before their message records.
        // Only inline message records can provide a statically known topic.
        .filter(|argument| resolve_value(&argument.value, scope).contains(FIELDS))
        .flat_map(|argument| topics_from_field_or_literals(&argument.value, scope, false))
        .map(|topic| edge(MessageRole::Producer, topic, call, file_path))
        .collect()
}

/// Creates edges from a Kafka reader or writer configuration.
fn edges_from_config(
    role: MessageRole,
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
) -> Vec<MessageEdge> {
    call.arguments
        .iter()
        .flat_map(|argument| config_topics(&argument.value, scope))
        .map(|topic| edge(role.clone(), topic, call, file_path))
        .collect()
}

/// Whether an argument is not a plain text, as the consumer name of AMQP is.
fn is_name_or_list(call: &CallStatement, index: usize, scope: &HashMap<String, String>) -> bool {
    let argument = call.arguments.get(index).map(|argument| &argument.value);
    argument.is_some_and(|text| unquote(text).is_none() || scope.values().any(|v| v == text))
}

/// Whether `call` stands for a literal of its type.
fn is_literal(call: &CallStatement) -> bool {
    let literal = format!("{}{FIELDS}", call.function_name);
    let mut arguments = call.arguments.iter();
    arguments.any(|argument| argument.value.starts_with(&literal))
}

/// Topics of a configuration. The other fields of its literal, such as the brokers, are none.
fn config_topics(raw: &str, scope: &HashMap<String, String>) -> Vec<String> {
    let (bound, resolved) = (bound_source(raw, scope), resolve_value(raw, scope));
    if !resolved.contains(FIELDS) {
        return topics_from_field_or_literals(raw, scope, false);
    }
    let field = |name| field_value(&bound, name).or_else(|| field_value(&resolved, name));
    ["Topic", "GroupTopics"]
        .into_iter()
        .filter_map(field)
        .flat_map(|topics| topics_from_field_or_literals(&topics, scope, true))
        .collect()
}

/// Creates consumer edges from a call argument at the supplied position.
fn consumer_from_argument(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
    index: usize,
) -> Vec<MessageEdge> {
    let is_topic = is_name_or_list(call, index, scope);
    consumer_topics(call, file_path, scope, index, is_topic)
}

fn consumer_topics(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
    index: usize,
    is_topic: bool,
) -> Vec<MessageEdge> {
    call.arguments
        .get(index)
        .into_iter()
        .flat_map(|argument| topics_from_field_or_literals(&argument.value, scope, is_topic))
        .map(|topic| edge(MessageRole::Consumer, topic, call, file_path))
        .collect()
}

/// Extracts explicit field values, string literals, or resolved topic expressions.
///
/// `is_topic`: the whole argument is the topic, not a record that may have one.
fn topics_from_field_or_literals(
    raw: &str,
    scope: &HashMap<String, String>,
    is_topic: bool,
) -> Vec<String> {
    // Evaluation replaces names inside the expression by values without quotes.
    let bound = bound_source(raw, scope);
    let raw = resolve_value(raw, scope);
    let field_value = field_value(&bound, "Topic")
        .or_else(|| field_value(&raw, "Topic"))
        .map(|value| resolve_value(value.trim_start_matches('&'), scope));
    let mut topics = field_value
        .as_deref()
        .map(topic_literals)
        .unwrap_or_default();
    let from_field = !topics.is_empty();
    if topics.is_empty() {
        if let Some(value) = field_value {
            let candidate = clean_topic(&value);
            if !candidate.is_empty() && !candidate.contains(['{', '}', '[', ']']) {
                topics.push(candidate);
            }
        }
    }
    if topics.is_empty() {
        topics = topic_literals(&raw);
    }
    if topics.is_empty() {
        let sources = collection_values(&bound);
        let literal = |at: usize| {
            let value = resolve_value(sources.get(at)?, scope);
            unquote(&value).is_some().then_some(value)
        };
        topics = collection_values(&raw)
            .into_iter()
            .enumerate()
            .map(|(at, value)| literal(at).unwrap_or(value))
            .collect();
    }
    if topics.is_empty() {
        let candidate = clean_topic(&raw);
        if !candidate.is_empty() && !candidate.contains(['{', '}', '[', ']']) {
            topics.push(candidate);
        }
    }
    topics.sort();
    topics.dedup();
    topics.retain(|topic| is_topic_text(topic, from_field, is_topic, scope));
    topics
}

/// One lowercase word may be any text, unless it is a literal in the place of a topic.
fn is_topic_text(
    topic: &str,
    from_field: bool,
    is_topic: bool,
    scope: &HashMap<String, String>,
) -> bool {
    (unquote(topic).is_some() && (from_field || is_topic))
        || !is_unresolved_identifier(literal_content(topic), scope)
}

/// Non-empty string literals of an expression.
fn topic_literals(raw: &str) -> Vec<String> {
    let mut literals = string_literals(raw);
    literals.retain(|literal| !literal.is_empty());
    literals
}

/// Extracts selector expressions from a Go collection literal such as `[]string{c.topic}`.
fn collection_values(raw: &str) -> Vec<String> {
    let Some((_, values)) = raw.split_once('{') else {
        return Vec::new();
    };
    let Some((values, _)) = values.rsplit_once('}') else {
        return Vec::new();
    };
    values
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect()
}

/// Returns true for an unbound lowercase identifier that cannot name a topic reliably.
fn is_unresolved_identifier(value: &str, scope: &HashMap<String, String>) -> bool {
    let mut characters = value.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
        && scope.get(value).is_none_or(|bound| bound == value)
}

/// Resolves a Go expression using values known in the enclosing callable scope.
fn resolve_value(raw: &str, scope: &HashMap<String, String>) -> String {
    evaluate_to_source(raw, scope)
}

/// Returns the value assigned to a field in a composite literal.
fn field_value(raw: &str, field: &str) -> Option<String> {
    let start = raw.find(&format!("{field}:"))? + field.len() + 1;
    let value = raw[start..].trim_start();
    let mut nesting = 0_u32;
    let mut end = value.len();
    for (index, character) in value.char_indices() {
        match character {
            '(' | '{' | '[' => nesting += 1,
            ')' | '}' | ']' if nesting == 0 => {
                end = index;
                break;
            }
            ')' | '}' | ']' => nesting -= 1,
            ',' if nesting == 0 => {
                end = index;
                break;
            }
            _ => {}
        }
    }
    Some(value[..end].trim().to_string())
}

/// Removes Go address and string syntax from a topic candidate.
fn clean_topic(raw: &str) -> String {
    let topic = raw
        .trim()
        .trim_start_matches('&')
        .trim_matches('"')
        .trim_matches('`')
        .to_string();
    // A local Config value and the package-level AppConfig value describe the
    // same mapstructure field, so preserve only that field as the destination.
    topic
        .strip_prefix("config.")
        .and_then(|value| value.rsplit('.').next())
        .map(str::to_string)
        .unwrap_or(topic)
}

/// Builds a Kafka message edge with the source call metadata retained.
fn edge(role: MessageRole, topic: String, call: &CallStatement, file_path: &str) -> MessageEdge {
    MessageEdge {
        protocol: CommunicationProtocol::Kafka,
        role,
        destination_kind: MessageDestinationKind::Topic,
        destination: literal_content(&topic).to_string(),
        exchange: None,
        routing_key: None,
        queue: None,
        topic: Some(topic),
        handler: None,
        function_name: call.enclosing_function_name.clone().unwrap_or_default(),
        function_hash: call.enclosing_function_hash.clone().unwrap_or_default(),
        call_arguments: call.arguments.clone(),
        file_path: file_path.to_string(),
        unresolved: vec![],
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{config_topics, topics_from_field_or_literals};

    #[test]
    /// Verifies topic parsing for nested record fields and literal topic lists.
    fn extracts_topics_from_kafka_record_and_lists() {
        assert_eq!(
            topics_from_field_or_literals(
                "&kafka.Message{TopicPartition: kafka.TopicPartition{Topic: strPtr(\"orders.created\")}}",
                &HashMap::new(),
                true
            ),
            vec!["orders.created"]
        );
        assert_eq!(
            topics_from_field_or_literals(
                "[]string{\"orders.created\", \"orders.retry\"}",
                &HashMap::new(),
                true
            ),
            vec!["\"orders.created\"", "\"orders.retry\""]
        );
        assert_eq!(
            topics_from_field_or_literals("[]string{consumer.topic}", &HashMap::new(), true),
            vec!["consumer.topic"]
        );
    }

    #[test]
    /// Verifies bare unresolved identifiers do not create false Kafka topics.
    fn rejects_unresolved_topic_identifiers() {
        assert!(topics_from_field_or_literals("topic", &HashMap::new(), true).is_empty());
        assert_eq!(
            topics_from_field_or_literals(
                "topic",
                &HashMap::from([(String::from("topic"), String::from("orders.created"))]),
                true
            ),
            vec!["orders.created"]
        );
    }

    #[test]
    fn brokers_of_a_configuration_are_no_topics() {
        let topics = |raw: &str| config_topics(raw, &HashMap::new());
        let brokers = "kafka.ReaderConfig{Brokers: []string{\"k:9092\"}";
        assert!(topics(&format!("{brokers}}}")).is_empty());
        let group = format!("{brokers}, GroupTopics: []string{{\"orders\", \"stock\"}}}}");
        assert_eq!(topics(&group), vec!["\"orders\"", "\"stock\""]);
    }
}
