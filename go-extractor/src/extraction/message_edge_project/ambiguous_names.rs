//! Methods whose callers are not known because another method has their name.

use models::{CommunicationProtocol, MessageEdge, Namespace, ParsedCallable};

use super::{FileSnapshot, package_matches};

/// Can a call of `callable`, a method of `source` with `edges`, mean another method of the name? If
/// the callers give the exchange or key of a RabbitMQ message or binding, only methods that they see count:
/// each service can have its own `publish`.
pub(super) fn is_ambiguous(
    edges: &[MessageEdge],
    callable: &ParsedCallable,
    source: &FileSnapshot,
    files: &[FileSnapshot],
) -> bool {
    if !matches!(callable.metadata.namespace, Namespace::Class(_)) {
        return false;
    }
    let same_name = |file: &&FileSnapshot| {
        let mut callables = file.callables.iter();
        callables.any(|c| c.metadata.name == callable.metadata.name)
    };
    let named: Vec<_> = files.iter().filter(same_name).collect();
    let count = |files: &mut dyn Iterator<Item = &&FileSnapshot>| {
        let callables = files.flat_map(|file| &file.callables);
        let same = callables.filter(|c| c.metadata.name == callable.metadata.name);
        same.count()
    };
    let is_parameter = |field: &Option<String>| {
        let mut parameters = callable.metadata.parameters.iter();
        parameters.any(|p| field.as_ref() == Some(&p.name))
    };
    let is_passed = edges.iter().any(|edge| {
        edge.protocol == CommunicationProtocol::RabbitMq
            && (is_parameter(&edge.exchange) || is_parameter(&edge.routing_key))
    });
    if !is_passed {
        return count(&mut named.iter()) > 1;
    }
    let mut callers = files.iter().filter(|file| package_matches(file, source));
    callers
        .any(|caller| count(&mut named.iter().filter(|other| package_matches(caller, other))) > 1)
}

#[cfg(test)]
mod tests {
    use models::ir::project::TypedFileRecord;

    use crate::extraction::{extract_syntactic, identify, message_edge_project};

    /// The routing keys of a service whose `publish` wraps the client method `client`. `more`: other
    /// files, the package `b` is another service.
    fn keys(client: &str, more: &[(&str, &str)]) -> Vec<String> {
        let own = format!(
            "package main\n\nimport amqp \"github.com/rabbitmq/amqp091-go\"\n\n\
             type broker struct{{ ch *amqp.Channel }}\n\n\
             func (b *broker) publish(key string) {{\n\tb.ch.{client}\"x\", key, false, false, nil)\n}}\n\n\
             func run(b *broker) {{\n\tb.publish(\"placed\")\n}}\n"
        );
        let sources = [("a/main.go", own.as_str())]
            .into_iter()
            .chain(more.iter().copied());
        let mut files: Vec<TypedFileRecord> = sources
            .map(|(path, code)| extract_syntactic(code, path).unwrap().into())
            .collect();
        files.iter_mut().for_each(identify);
        message_edge_project::resolve_message_edges(&mut files);
        let edges = files[0].raw_message_edges.iter();
        edges.filter_map(|edge| edge.routing_key.clone()).collect()
    }

    const OTHER: &str =
        "package main\n\ntype box struct{}\n\nfunc (b *box) publish(key string) {}\n";

    #[test]
    fn the_method_of_another_service_is_another_one() {
        for client in [
            "Publish(",
            "PublishWithContext(ctx, ",
            "PublishWithDeferredConfirm(",
            "PublishWithDeferredConfirmWithContext(ctx, ",
        ] {
            assert_eq!(keys(client, &[]), ["\"placed\""], "{client}");
            assert_eq!(
                keys(client, &[("b/main.go", OTHER)]),
                ["\"placed\""],
                "{client}"
            );
        }
    }

    #[test]
    fn two_methods_of_one_package_are_ambiguous() {
        assert_eq!(keys("Publish(", &[("a/box.go", OTHER)]), ["key"]);
    }
}
