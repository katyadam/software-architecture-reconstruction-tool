use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::Argument;

#[derive(Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Clone)]
pub enum CommunicationProtocol {
    RabbitMq,
    Kafka,
    Grpc,
    Http,
}

#[derive(Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Clone)]
pub enum MessageRole {
    Producer,
    Consumer,
    QueueDeclaration,
    TopicDeclaration,
    Binding,
    ExchangeDeclaration(ExchangeType),
}

/// How a RabbitMQ exchange routes a message to its bindings.
#[derive(Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Clone, Copy)]
pub enum ExchangeType {
    Direct,
    Fanout,
    Topic,
    /// By the headers of the message, which no edge has.
    Headers,
}

#[derive(Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Clone)]
pub enum MessageDestinationKind {
    Queue,
    Topic,
    ExchangeRoutingKey,
    /// A gRPC service name, optionally followed by a slash and RPC method.
    GrpcService,
    Unknown,
}

#[derive(Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Clone)]
pub struct MessageEdge {
    pub protocol: CommunicationProtocol,
    pub role: MessageRole,
    pub destination_kind: MessageDestinationKind,
    pub destination: String,
    pub exchange: Option<String>,
    pub routing_key: Option<String>,
    pub queue: Option<String>,
    pub topic: Option<String>,
    pub handler: Option<String>,
    pub function_name: String,
    pub function_hash: String,
    pub call_arguments: Vec<Argument>,
    pub file_path: String,
    /// The fields whose value is not known: they hold source text. Empty in files
    /// written before the field existed.
    #[serde(default)]
    pub unresolved: Vec<UnresolvedField>,
}

/// A field that says where a message goes.
#[derive(Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum DestinationField {
    Topic,
    Queue,
    Exchange,
    RoutingKey,
}

impl DestinationField {
    pub const ALL: [Self; 4] = [Self::Topic, Self::Queue, Self::Exchange, Self::RoutingKey];
}

#[derive(Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Clone)]
pub struct UnresolvedField {
    pub field: DestinationField,
    /// The declaration in the project the field reads: equal for two edges only if
    /// both read the same one.
    #[serde(default)]
    pub definition: Option<String>,
    /// The field holds the value of a constant whose name is only similar.
    #[serde(default)]
    pub guess: bool,
    /// What is known of a routing key, with `OPEN_PART` for the rest: `"stock." + s` is `stock.{?}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_part: Option<String>,
}

/// Stands in a `known_part` for one or more words, or a part of one.
pub const OPEN_PART: &str = "{?}";

impl MessageDestinationKind {
    /// The fields that address a destination of this kind.
    pub fn fields(&self) -> &'static [DestinationField] {
        match self {
            Self::Topic => &[DestinationField::Topic],
            Self::Queue => &[DestinationField::Queue],
            Self::ExchangeRoutingKey => &[DestinationField::Exchange, DestinationField::RoutingKey],
            Self::GrpcService | Self::Unknown => &[],
        }
    }
}

impl MessageEdge {
    pub fn field(&self, field: DestinationField) -> Option<&str> {
        match field {
            DestinationField::Topic => self.topic.as_deref(),
            DestinationField::Queue => self.queue.as_deref(),
            DestinationField::Exchange => self.exchange.as_deref(),
            DestinationField::RoutingKey => self.routing_key.as_deref(),
        }
    }

    pub fn field_mut(&mut self, field: DestinationField) -> &mut Option<String> {
        match field {
            DestinationField::Topic => &mut self.topic,
            DestinationField::Queue => &mut self.queue,
            DestinationField::Exchange => &mut self.exchange,
            DestinationField::RoutingKey => &mut self.routing_key,
        }
    }

    /// The mark of `field`; `None` if its value is known or it has none.
    pub fn unresolved(&self, field: DestinationField) -> Option<&UnresolvedField> {
        self.unresolved.iter().find(|u| u.field == field)
    }

    /// Marks `field` as unresolved or, with `None`, as resolved.
    pub fn mark(&mut self, field: DestinationField, mark: Option<UnresolvedField>) {
        self.unresolved.retain(|u| u.field != field);
        self.unresolved.extend(mark);
    }

    /// Whether both edges agree on every field that addresses `self`, by value or by the
    /// declaration they read. `Some(false)`: only the text of an unknown value is equal.
    ///
    /// On a topic, a routing key is the class of the message. A reader that names one gets
    /// no other class.
    pub fn agreement_on_destination(&self, other: &Self) -> Option<bool> {
        let classes = (&self.routing_key, &other.routing_key);
        if self.destination_kind == MessageDestinationKind::Topic
            && let (Some(sent), Some(read)) = classes
            && sent != read
        {
            return None;
        }
        self.agreement_on(other, self.destination_kind.fields())
    }

    /// `agreement_on_destination` for the given `fields`. Queues that the server names are
    /// not proven to be the same.
    pub fn agreement_on(&self, other: &Self, fields: &[DestinationField]) -> Option<bool> {
        let mut proven = true;
        for field in fields {
            let marks = (self.unresolved(*field), other.unresolved(*field));
            if let (Some(a), Some(b)) = marks
                && a.definition.is_some()
                && a.definition == b.definition
            {
                continue;
            }
            if self.field(*field) != other.field(*field) {
                return None;
            }
            let value = |mark: Option<&UnresolvedField>| mark.is_none_or(|mark| mark.guess);
            // The server names a queue without a name: each is another one.
            let named = *field != DestinationField::Queue || self.queue.as_deref() != Some("");
            proven &= named && value(marks.0) && value(marks.1);
        }
        Some(proven)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files written before the field existed still load (#173).
    #[test]
    fn edge_without_marks_loads() {
        let old = r#"{"protocol":"Kafka","role":"Producer","destination_kind":"Topic",
            "destination":"t","topic":"t","exchange":null,"routing_key":null,"queue":null,
            "handler":null,"function_name":"f","function_hash":"h","call_arguments":[],
            "file_path":"a.py"}"#;
        let mut edge: MessageEdge = serde_json::from_str(old).unwrap();
        assert!(edge.unresolved.is_empty());
        let field = DestinationField::Topic;
        let mark = |definition: Option<&str>, guess| UnresolvedField {
            field,
            definition: definition.map(str::to_string),
            guess,
            known_part: None,
        };
        edge.mark(field, Some(mark(None, false)));
        let json = serde_json::to_value(&edge).unwrap();
        assert_eq!(json["unresolved"][0]["field"], "topic");
        assert_eq!(edge.agreement_on_destination(&edge), Some(false));
        edge.mark(field, Some(mark(None, true)));
        assert_eq!(edge.agreement_on_destination(&edge), Some(true));
        // One declaration, written in two ways.
        edge.mark(field, Some(mark(Some("c.go#T"), false)));
        let mut other = edge.clone();
        other.topic = Some("app.t".into());
        assert_eq!(edge.agreement_on_destination(&other), Some(true));
        // The server names both queues.
        edge.queue = Some(String::new());
        let queue = &[DestinationField::Queue];
        assert_eq!(edge.agreement_on(&edge, queue), Some(false));
    }
}
