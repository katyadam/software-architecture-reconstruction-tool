//! Replies of command handlers to sagas.
//!
//! The framework subscribes each saga to the channel `<class of the saga>-reply` and sends that
//! channel along with each command of the saga. A handler answers there.

use models::{
    Callable, MessageEdge, MessageRole,
    ir::{language::Language, project::Sited, project::TypedFileRecord},
};
use statix::strings::unquote;

use super::{
    SAGAS,
    delivery::{binary_name, with_supertypes},
    kafka_edge,
};
use crate::{
    extraction::{
        calls::targets::simple_name,
        constants::text,
        type_imports::{TypeIndex, resolve as declaration},
        type_names::in_package,
    },
    parsing::calls::split_receiver_and_name,
};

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
        // A direct call names its own channel for the reply, or none.
        let is_built = |e: &&Sited<MessageEdge>| e.call_arguments.is_empty();
        let of_role = edges[at].iter().filter(is_built);
        let of_role = of_role.filter(move |e| e.role == role);
        of_role.filter_map(move |e| Some((e, command(e, &files[at], files, index)?)))
    };
    let mut found = Vec::new();
    for (at, file) in files.iter().enumerate() {
        let Some(saga) = saga_of(file, index) else {
            continue;
        };
        let sent: Vec<Command> = (0..files.len())
            .filter(|other| !edges[*other].is_empty() && uses(file, &files[*other], index))
            .flat_map(|other| {
                let sent = commands(other, MessageRole::Producer);
                let sent = sent.filter(move |(e, _)| other == at || names(file, &e.function_name));
                sent.map(|(_, c)| c)
            })
            .collect();
        let channel = format!("\"{}-reply\"", saga.replace('$', "_DLR_"));
        let before = found.len();
        for (other, handling) in files.iter().enumerate() {
            let handlers = commands(other, MessageRole::Consumer);
            let handlers = handlers.filter(|(e, c)| sent.contains(c) && answers(e, handling));
            found.extend(handlers.map(|(h, _)| (other, reply(h, channel.clone()))));
        }
        if found.len() > before {
            let reads = kafka_edge(MessageRole::Consumer, channel, None, &file.file_path);
            found.push((at, reads));
        }
    }
    found
}

/// The message on `channel` that `handler` sends.
fn reply(handler: &MessageEdge, channel: String) -> MessageEdge {
    MessageEdge {
        function_name: handler.function_name.clone(),
        function_hash: handler.function_hash.clone(),
        ..kafka_edge(MessageRole::Producer, channel, None, &handler.file_path)
    }
}

/// The class name of the saga that `file` declares, if its commands ask for a reply there.
// ponytail: one step without a reply hides the replies to all steps; bind each step to its command
// if real projects mix them.
fn saga_of(file: &TypedFileRecord, index: &TypeIndex) -> Option<String> {
    if file.language != Language::Java || Language::Java.is_test_path(&file.file_path) {
        return None;
    }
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
    if !asks {
        return None;
    }
    let types = file.declared_types.supertypes.keys();
    let mut types = types.map(|path| in_package(&file.declared_types.package, path));
    let saga = types.find(|class| {
        let all = with_supertypes(class, index);
        SAGAS.iter().any(|saga| all.contains(*saga))
    })?;
    Some(binary_name(&saga))
}

/// Is `other` the file of the saga, or one with a class that the saga names?
fn uses(saga: &TypedFileRecord, other: &TypedFileRecord, index: &TypeIndex) -> bool {
    let is_other = |name: &String| {
        declaration(name, saga, index).is_some_and(|(f, _)| f.file_path == other.file_path)
    };
    saga.file_path == other.file_path || saga.declared_types.mentioned.iter().any(is_other)
}

/// Does `saga` call the method `header` of its proxy, or read the field of that name?
fn names(saga: &TypedFileRecord, header: &str) -> bool {
    let name = simple_name(header);
    let is_named = |argument: &String| {
        let owner = argument.trim().strip_suffix(name);
        owner.is_some_and(|o| o.ends_with('.') || o.ends_with("::"))
    };
    saga.call_statements.iter().any(|call| {
        let called = split_receiver_and_name(&call.metadata.function_name);
        called.is_some_and(|(_, n)| n == name) || call.raw_arguments.iter().any(is_named)
    })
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

/// Does the handler method of `edge` return a reply? `false` if it is not known.
fn answers(edge: &MessageEdge, file: &TypedFileRecord) -> bool {
    let methods = file.callables.iter().map(|c| &c.metadata);
    let named = methods.filter(|c| edge.handler.as_deref() == Some(simple_name(&c.name)));
    let named: Vec<_> = named.collect();
    let returns = |c: &&Callable| c.return_type.as_deref() != Some("void");
    // An annotated method is the function of its edge; a builder only names one.
    match named.iter().find(|c| c.hash == edge.function_hash) {
        Some(method) => returns(method),
        None => !named.is_empty() && named.iter().all(returns),
    }
}
