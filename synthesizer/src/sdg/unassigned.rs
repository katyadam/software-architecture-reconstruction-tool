//! Counts of the code elements outside every configured service.

use models::{
    Endpoint, MessageEdge, RestCall,
    configuration::{ServiceDescription, assign_service},
};
use serde::Serialize;

/// Elements no configured service owns; none of them ends an SDG connection.
#[derive(Debug, Default, Serialize, Clone, Copy, PartialEq, Eq)]
pub struct Unassigned {
    pub restcalls: usize,
    pub endpoints: usize,
    pub message_edges: usize,
}

impl Unassigned {
    pub fn count(
        endpoints: &[Endpoint],
        restcalls: &[RestCall],
        message_edges: &[MessageEdge],
        services: &[ServiceDescription],
    ) -> Self {
        let outside = |file: &str| assign_service(file, services).is_none();
        Self {
            restcalls: restcalls.iter().filter(|c| outside(&c.file_path)).count(),
            endpoints: endpoints.iter().filter(|e| outside(&e.file_path)).count(),
            message_edges: message_edges
                .iter()
                .filter(|m| outside(&m.file_path))
                .count(),
        }
    }
}
