//! Methods with a handler annotation.

use models::{MessageEdge, MessageRole, ir::project::Sited};
use tree_sitter::Node;

use super::{CLASS, SourceFile, named_children};

const ANNOTATIONS: &[&str] = &["EventuateDomainEventHandler", "EventuateCommandHandler"];

/// `@EventuateDomainEventHandler(subscriberId = "s", channel = "c") void m(DomainEventEnvelope<X> e)`.
pub(super) fn annotated(method: Node, file: &SourceFile) -> Option<Sited<MessageEdge>> {
    let modifiers = named_children(method)
        .into_iter()
        .find(|c| c.kind() == "modifiers")?;
    let annotation = named_children(modifiers).into_iter().find(|a| {
        let name = a.child_by_field_name("name").map(|n| file.text(n));
        let is_handler = |name| ANNOTATIONS.iter().any(|a| file.is_tram_type(name, a));
        a.kind() == "annotation" && name.is_some_and(is_handler)
    })?;
    let values = named_children(annotation.child_by_field_name("arguments")?);
    let channel = values.into_iter().find_map(|pair| {
        let key = file.text(pair.child_by_field_name("key")?);
        (key == "channel").then(|| pair.child_by_field_name("value"))?
    })?;
    let message = message_class(method, file)?;
    // A node of the method, so that the method is the function around it.
    let mut edge = file.edge(
        MessageRole::Consumer,
        (file.channel(channel), message),
        annotation,
    );
    edge.offset = None;
    edge.handler = Some(file.text(method.child_by_field_name("name")?).to_string());
    Some(edge)
}

/// The class `X` of the only parameter, `DomainEventEnvelope<X>` or `CommandMessage<X>`.
fn message_class(method: Node, file: &SourceFile) -> Option<String> {
    let parameters = named_children(method.child_by_field_name("parameters")?);
    let envelope = parameters.first()?.child_by_field_name("type")?;
    let arguments = named_children(envelope)
        .into_iter()
        .find(|c| c.kind() == "type_arguments")?;
    let class = named_children(arguments).into_iter().next()?;
    Some(format!("{}{CLASS}", file.text(class)))
}
