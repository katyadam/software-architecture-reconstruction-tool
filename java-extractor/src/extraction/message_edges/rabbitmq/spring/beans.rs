//! The names of the queues and exchanges in bindings, which other methods declare.

use models::{
    DestinationField, MessageEdge, MessageRole,
    ir::project::{Sited, TypedFileRecord},
    placeholders::OPEN,
};
use statix::strings::unquote;

use super::{OBJECT, declarations::made};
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

/// The name of the queue or exchange, by `field`, that `source` gives in the method of `reader`: one that
/// it makes there, a method of the file or a parameter. Other variables are unknown.
fn name(
    source: &str,
    field: DestinationField,
    reader: Reader,
    files: &[TypedFileRecord],
) -> Option<String> {
    if let Some((kind, name)) = made(source) {
        return (kind.is_some() == (field == DestinationField::Exchange)).then_some(name);
    }
    let (edge, file) = reader;
    let mut methods = file.callables.iter().map(|method| &method.metadata);
    if let Some(called) = source.strip_suffix("()") {
        let called = format!(" {}(", called.trim_start_matches("this."));
        let mut methods = methods.filter(|method| method.name.contains(&called));
        let method = methods.next().filter(|_| methods.next().is_none())?;
        return name_from((file, &method.hash), field, reader);
    }
    let method = methods.find(|method| method.hash == edge.function_hash)?;
    let parameter = method.parameters.iter().find(|p| p.name == source)?;
    let asked = file.declared_types.qualifiers.get(&method.hash);
    let asked = asked.and_then(|names| names.get(source));
    let wanted = (file, last_part(parameter.datatype.as_ref()?));
    let (file, bean) = Objects::bean(files, wanted, source, asked.map_or(&[], |a| a))?;
    name_from((file, bean.method.as_deref()?), field, reader)
}

/// The name of the only object that the method with this hash makes, as the reader has to write it.
fn name_from(
    (file, hash): (&TypedFileRecord, &str),
    field: DestinationField,
    (edge, reader): Reader,
) -> Option<String> {
    let made = file
        .raw_message_edges
        .iter()
        .filter(|e| e.function_hash == hash);
    let mut made = made.filter(|e| {
        matches!(
            e.role,
            MessageRole::QueueDeclaration | MessageRole::ExchangeDeclaration(_)
        )
    });
    let name = made
        .next()
        .filter(|_| made.next().is_none())?
        .field(field)?;
    if unquote(name).is_some() || name.starts_with(OPEN) {
        return Some(name.to_string());
    }
    // A variable of one method is another one in the other.
    let bound = [(file, hash), (reader, &edge.function_hash)];
    let bound = bound.map(|(file, hash)| file.declared_types.bound.get(hash));
    let mut words = name.split(|c: char| !c.is_alphanumeric() && c != '_');
    let is_bound = words.any(|word| bound.iter().flatten().any(|names| names.contains(word)));
    // Another file reads `Names.QUEUE`, but not the constants of this one.
    let is_seen = name.contains('.') && !name.contains(['"', '+']);
    let is_seen = is_seen || file.file_path == reader.file_path;
    (is_seen && !is_bound && !name.is_empty()).then(|| name.to_string())
}
