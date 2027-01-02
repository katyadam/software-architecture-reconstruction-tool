//! Spring AMQP: queues, exchanges and bindings that are objects, most of them beans.

pub(crate) mod beans;
pub(crate) mod declarations;

/// Starts a field with the source of a queue or exchange instead of its name, until `beans` finds that.
const OBJECT: &str = "@Bean ";
