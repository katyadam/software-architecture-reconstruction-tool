//! RabbitMQ in Java: the client library, Spring AMQP and message handler contracts.

pub(crate) mod events;
mod identification;
pub(crate) mod payloads;

pub use identification::RabbitMqIdentificationStrategy;
