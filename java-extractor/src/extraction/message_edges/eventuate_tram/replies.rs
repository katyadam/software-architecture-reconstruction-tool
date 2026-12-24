//! Replies of command handlers to sagas.
//!
//! The framework subscribes each saga to the channel `<class of the saga>-reply` and sends that
//! channel along with each command of the saga. A handler answers there.

use models::{
    MessageEdge, MessageRole,
    ir::{language::Language, project::Sited, project::TypedFileRecord},
};
use statix::strings::unquote;

use super::{
    PACKAGE,
    delivery::{binary_name, qualified},
    kafka_edge,
};
use crate::{
    extraction::{
        calls::targets::simple_name,
        constants::text,
        type_imports::{TypeIndex, resolve as declaration},
    },
    parsing::calls::split_receiver_and_name,
};

const SAGA_TYPES: &[&str] = &["SimpleSaga", "Saga"];

/// A command on a channel, both known.
type Command = (String, String);

/// The replies to the sagas of `files`, each with the position of its file. `edges`: the edges
/// of each file with known classes.
pub(super) fn replies(
    files: &[TypedFileRecord],
    index: &TypeIndex,
    edges: &[Vec<Sited<MessageEdge>>],
) -> Vec<(usize, MessageEdge)> {
    let commands = |at: usize, role: MessageRole| {
        let of_role = edges[at].iter().filter(move |e| e.role == role);
        of_role.filter_map(move |e| Some((e, command(e, &files[at], files, index)?)))
    };
    let mut found = Vec::new();
    for (at, file) in files.iter().enumerate() {
        let Some(saga) = saga_of(file, index) else {
            continue;
        };
        let sent: Vec<Command> = (0..files.len())
            .filter(|other| !edges[*other].is_empty() && uses(file, &files[*other], index))
            .flat_map(|other| commands(other, MessageRole::Producer).map(|(_, c)| c))
            .collect();
        let channel = format!("\"{}-reply\"", saga.replace('$', "_DLR_"));
        let before = found.len();
        for (other, handling) in files.iter().enumerate() {
            let handlers = commands(other, MessageRole::Consumer);
            let handlers = handlers.filter(|(e, c)| sent.contains(c) && answers(e, handling));
            found.extend(handlers.map(|(handler, _)| {
                let reply = MessageEdge {
                    function_name: handler.function_name.clone(),
                    function_hash: handler.function_hash.clone(),
                    ..kafka_edge(
                        MessageRole::Producer,
                        channel.clone(),
                        None,
                        &handling.file_path,
                    )
                };
                (other, reply)
            }));
        }
        if found.len() > before {
            let reads = kafka_edge(MessageRole::Consumer, channel, None, &file.file_path);
            found.push((at, reads));
        }
    }
    found
}

/// The class name of the saga that `file` declares, if its commands ask for a reply there.
// ponytail: one step without a reply hides the replies to all steps; bind each step to its command
// if real projects mix them.
fn saga_of(file: &TypedFileRecord, index: &TypeIndex) -> Option<String> {
    if file.language != Language::Java {
        return None;
    }
    let types = &file.declared_types;
    let is_saga = |written: &String| {
        let name = qualified(written, file, index);
        name.starts_with(PACKAGE) && SAGA_TYPES.contains(&name.rsplit('.').next().unwrap_or(""))
    };
    let mut declared = types.supertypes.iter();
    let (path, _) = declared.find(|(_, supertypes)| supertypes.iter().any(is_saga))?;
    let calls = |method: &str| {
        file.call_statements.iter().any(|c| {
            split_receiver_and_name(&c.metadata.function_name).is_some_and(|(_, n)| n == method)
        })
    };
    let has_own_type = file
        .callables
        .iter()
        .any(|c| simple_name(&c.metadata.name) == "getSagaType");
    let asks = calls("invokeParticipant") && !calls("notifyParticipant") && !has_own_type;
    asks.then(|| binary_name(&qualified(path, file, index)))
}

/// Is `other` the file of the saga, or one with a class that the saga names?
fn uses(saga: &TypedFileRecord, other: &TypedFileRecord, index: &TypeIndex) -> bool {
    let is_other = |name: &String| {
        declaration(name, saga, index).is_some_and(|(f, _)| f.file_path == other.file_path)
    };
    saga.file_path == other.file_path || saga.declared_types.mentioned.iter().any(is_other)
}

fn command(
    edge: &MessageEdge,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
    index: &TypeIndex,
) -> Option<Command> {
    let class = edge.routing_key.clone()?;
    let source = edge.topic.as_deref()?;
    if let Some(literal) = unquote(source) {
        return Some((literal.to_string(), class));
    }
    let owner = file.declared_types.declaring(source).unwrap_or_default();
    let channel = text(source, owner, &edge.function_hash, file, files, index)?;
    Some((channel, class))
}

/// Does the handler method of `edge` return a reply?
fn answers(edge: &MessageEdge, file: &TypedFileRecord) -> bool {
    let mut methods = file
        .callables
        .iter()
        .map(|c| &c.metadata)
        .filter(|c| edge.handler.as_deref() == Some(simple_name(&c.name)))
        .peekable();
    methods.peek().is_some() && methods.all(|c| c.return_type.as_deref() != Some("void"))
}
