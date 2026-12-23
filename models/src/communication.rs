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
}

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

    /// Whether both edges name the same value for every field that addresses `self`, and
    /// whether that is proven: `Some(false)` is only the same text for an unknown value.
    pub fn agreement_on_destination(&self, other: &Self) -> Option<bool> {
        self.agreement_on(other, self.destination_kind.fields())
    }

    /// `agreement_on_destination` for the given `fields`.
    pub fn agreement_on(&self, other: &Self, fields: &[DestinationField]) -> Option<bool> {
        let equal = |field: &DestinationField| self.field(*field) == other.field(*field);
        let proven =
            |field: &DestinationField| match (self.unresolved(*field), other.unresolved(*field)) {
                (None, None) => true,
                (Some(a), Some(b)) => a.definition.is_some() && a.definition == b.definition,
                _ => false,
            };
        fields.iter().all(equal).then(|| fields.iter().all(proven))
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
        let definition = None;
        edge.mark(field, Some(UnresolvedField { field, definition }));
        let json = serde_json::to_value(&edge).unwrap();
        assert_eq!(json["unresolved"][0]["field"], "topic");
        assert_eq!(edge.agreement_on_destination(&edge), Some(false));
    }
}
