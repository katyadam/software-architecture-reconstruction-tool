//! aio_pika: its methods are named like those of many libraries, so a call counts only on an
//! object that is known to be a queue or an exchange.

use models::{CallStatement, Import, MessageEdge};

use super::{
    RabbitMqIdentificationStrategy, argument,
    declared::{Declared, Kind},
};
use crate::extraction::message_edges::clean_value;

const PACKAGE: &str = "aio_pika";
pub(super) const METHODS: &[&str] = &[
    "publish",
    "bind",
    "consume",
    "iterator",
    "get",
    "declare_exchange",
];

pub(super) fn is_import(import: &Import) -> bool {
    [&import.orig_module, &import.orig_name]
        .iter()
        .any(|part| part.split('.').next() == Some(PACKAGE))
}

/// The edge of `call`. `declared`: the queue or exchange that an object stands for.
pub(super) fn identify(
    strategy: &RabbitMqIdentificationStrategy,
    call: &CallStatement,
    file_path: &str,
    declared: impl Fn(&str) -> Option<Declared>,
) -> Option<MessageEdge> {
    let (object, method) = call.function_name.rsplit_once('.')?;
    if method == "declare_exchange" {
        return strategy.exchange_declaration("name", call, file_path);
    }
    let Declared { kind, name } = declared(object)?;
    match (kind, method) {
        (Kind::Exchange, "publish") => strategy.publication(Some(name), call, file_path),
        (Kind::Queue, "bind") => strategy.binding(name, "exchange", 0, call, file_path),
        (Kind::Queue, "consume" | "iterator" | "get") => {
            let handler = argument(&call.arguments, &["callback"], 0);
            let handler = handler.filter(|_| method == "consume").map(clean_value);
            Some(strategy.consumption(name, handler, call, file_path))
        }
        _ => None,
    }
}
