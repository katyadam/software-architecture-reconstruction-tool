//! The names of the queues and exchanges in bindings, which other methods declare.

use models::{
    DestinationField, MessageEdge,
    MessageRole::{ExchangeDeclaration, QueueDeclaration},
    ir::project::{Sited, TypedFileRecord},
    placeholders::OPEN,
};
use statix::strings::unquote;

use super::OBJECT;
use crate::extraction::{calls::targets::last_part, objects::Objects};

/// An edge and its file.
type Reader<'a> = (&'a MessageEdge, &'a TypedFileRecord);

/// Names the queues and exchanges in the bindings of `files`. One without such a name goes.
pub(crate) fn resolve(files: &mut [TypedFileRecord]) {
    let named = files.iter().map(|file| {
        let edges = file.raw_message_edges.iter();
        edges.filter_map(|e| named(e, file, files)).collect()
    });
    let named: Vec<Vec<_>> = named.collect();
    for (file, edges) in files.iter_mut().zip(named) {
        file.raw_message_edges = edges;
    }
}

fn named(
    edge: &Sited<MessageEdge>,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> Option<Sited<MessageEdge>> {
    let mut named = edge.clone();
    for field in [DestinationField::Queue, DestinationField::Exchange] {
        if let Some(source) = edge.field(field).and_then(|text| text.strip_prefix(OBJECT)) {
            let name = name(source, field, (edge, file), files)?;
            named.destination = name.clone();
            *named.field_mut(field) = Some(name);
        }
    }
    Some(named)
}

/// The name of the queue or exchange, by `field`, that `source` gives in the method of `reader`: that of
/// a bean method of the class, called without arguments, or of the bean that a parameter gets.
fn name(
    source: &str,
    field: DestinationField,
    reader: Reader,
    files: &[TypedFileRecord],
) -> Option<String> {
    let (edge, file) = reader;
    let methods = file.callables.iter().map(|method| &method.metadata);
    let method = methods.clone().find(|m| m.hash == edge.function_hash)?;
    if let Some(call) = source.strip_suffix(')') {
        let called = call.trim_end().strip_suffix('(')?.trim_end();
        let called = format!(" {}(", called.trim_start_matches("this."));
        let mut called = methods.filter(|m| {
            m.namespace == method.namespace && m.parameters.is_empty() && m.name.contains(&called)
        });
        let called = called.next().filter(|_| called.next().is_none())?;
        let mut beans = file.declared_types.client_beans.iter();
        let bean = beans.find_map(|b| b.method.as_deref().filter(|hash| *hash == called.hash));
        return name_from((file, bean?), field, reader);
    }
    let parameter = method.parameters.iter().find(|p| p.name == source)?;
    let asked = file.declared_types.qualifiers.get(&method.hash);
    let asked = asked.and_then(|names| names.get(source));
    let wanted = (file, last_part(parameter.datatype.as_ref()?));
    let (file, bean) = Objects::bean(files, wanted, source, asked.map_or(&[], |a| a))?;
    name_from((file, bean.method.as_deref()?), field, reader)
}

/// The name of the only object that the method with this hash makes, if the code of the reader means
/// the same by it.
fn name_from(
    (file, hash): (&TypedFileRecord, &str),
    field: DestinationField,
    (edge, reader): Reader,
) -> Option<String> {
    let edges = file.raw_message_edges.iter();
    let edges = edges.filter(|e| e.function_hash == hash);
    let mut made = edges.filter(|e| matches!(e.role, QueueDeclaration | ExchangeDeclaration(_)));
    let object = made.next().filter(|_| made.next().is_none())?;
    let name = object.field(field).filter(|name| !name.is_empty())?;
    // A variable of one method, or the constant of one class, is another one elsewhere.
    let types = &file.declared_types;
    let bound = [hash, &edge.function_hash].map(|hash| types.bound.get(hash));
    let is_other = |word| {
        let classes = types.constants.values();
        bound.iter().flatten().any(|names| names.contains(word))
            || classes.filter(|names| names.contains_key(word)).count() > 1
    };
    let mut words = name.split(|c: char| !c.is_alphanumeric() && c != '_');
    let is_value = unquote(name).is_some() || name.starts_with(OPEN);
    let is_seen = file.file_path == reader.file_path && !words.any(is_other);
    (is_value || is_seen).then(|| name.to_string())
}
