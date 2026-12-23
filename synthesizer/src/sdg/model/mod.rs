pub mod bolt;

use crate::sdg::{interaction_kind::InteractionKind, matching::MatchTag};
use models::{Endpoint, MessageEdge, RestCall, configuration::ServiceDescription};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(ToSchema, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Sdg {
    pub services: Vec<Service>,
    pub connections: Vec<Connection>,
    #[serde(default)]
    pub message_connections: Vec<MessageConnection>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    pub endpoints: Vec<Endpoint>,
    pub urls: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, PartialEq, Eq)]
pub struct Connection {
    pub source_id: String,
    pub target_id: String,
    pub requests: Vec<Request>,
    /// Rollup over `requests` -- `Business` wins any tie. See [`InteractionKind`].
    #[serde(default)]
    pub kind: InteractionKind,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, PartialEq, Eq)]
pub struct Request {
    pub endpoint: Endpoint,
    pub restcall: RestCall,
    /// Which architectural view this single interaction belongs to.
    #[serde(default)]
    pub kind: InteractionKind,
    /// How `endpoint` was matched to `restcall`.
    #[serde(rename = "match", default)]
    pub match_tag: MatchTag,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, PartialEq, Eq)]
pub struct MessageConnection {
    pub source_id: String,
    pub target_id: String,
    pub messages: Vec<MessageRequest>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, PartialEq, Eq)]
pub struct MessageRequest {
    pub producer: MessageEdge,
    pub consumer: MessageEdge,
    /// The edges only share the text of a destination whose value is not known.
    #[serde(default)]
    pub unresolved: bool,
}

impl Sdg {
    /// Drops the message links that rest on the text of an unknown destination.
    pub fn drop_unresolved_messages(&mut self) {
        for connection in &mut self.message_connections {
            connection.messages.retain(|message| !message.unresolved);
        }
        self.message_connections.retain(|c| !c.messages.is_empty());
    }
}

#[derive(Debug, Clone)]
pub struct AssignedEndpoint {
    pub data: Endpoint,
    pub service: ServiceDescription,
}

impl AssignedEndpoint {
    pub fn new(data: Endpoint, service: ServiceDescription) -> Self {
        Self { data, service }
    }
}

#[derive(Debug, Clone)]
pub struct AssignedRestCall {
    pub data: RestCall,
    pub service: ServiceDescription,
}

#[derive(Debug, Clone)]
pub struct AssignedMessageEdge {
    pub data: MessageEdge,
    pub service: ServiceDescription,
}

impl AssignedMessageEdge {
    pub fn new(data: MessageEdge, service: ServiceDescription) -> Self {
        Self { data, service }
    }
}

impl AssignedRestCall {
    pub fn new(data: RestCall, service: ServiceDescription) -> Self {
        Self { data, service }
    }
}
