//! RabbitMQ in Java: the client library, Spring AMQP and message handler contracts.

mod declared_queues;
pub(crate) mod events;
mod identification;
mod in_loops;
mod listener_queues;
pub(crate) mod payloads;
pub(crate) mod spring;
pub(super) mod topology;

pub use identification::RabbitMqIdentificationStrategy;
