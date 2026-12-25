//! Which created objects are sent over RabbitMQ to a queue named after their class.
//!
//! A library that hands a message to the `MessageHandler<E>` of its class hides the queue from the
//! code that sends. So the producer of `E` is the code that creates one, if a function that sends
//! with a RabbitMQ client takes an `E` or a supertype (`rabbitmq_payloads`), and if the module of
//! that function and that of the creating code can use each other.

use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
};

use models::{
    AssignmentKey, CallStatement, CommunicationProtocol, MessageEdge, MessageRole,
    ParsedCallStatement, Scope,
    ir::{
        language::Language,
        language_rules::FindCalls,
        project::{Sited, TypedFileRecord},
        syntax::SentObject,
    },
};

use super::{
    eventuate_tram::delivery::{qualified, with_supertypes},
    rabbitmq::event_producer,
    rabbitmq_payloads::{CARRIERS, converts},
};
use crate::{
    extraction::{
        calls::targets::Callers,
        endpoints::spring_data_rest::module_root,
        type_imports::{TypeIndex, by_type, import_edges},
    },
    parsing::calls::split_receiver_and_name,
};

const NEW: &str = "new ";

/// Adds a producer for each created object that is sent.
pub(crate) fn resolve(files: &mut [TypedFileRecord]) {
    let handles = |f: &TypedFileRecord| f.raw_message_edges.iter().any(|e| handled(e).is_some());
    let has_handlers = files.iter().any(handles);
    // Without handlers of a class, only the sender can tell that the queue is named after it.
    let is_named_by_class = |sent: &SentObject| has_handlers || sent.reads_class;
    let sends = |f: &TypedFileRecord| f.declared_types.sent.iter().any(is_named_by_class);
    if !files.iter().any(sends) {
        return;
    }
    let java = files.iter().filter(|f| f.language == Language::Java);
    let java: Vec<&TypedFileRecord> = java.collect();
    let index = by_type(&java);
    let senders = Senders::of(files, &java, &index, is_named_by_class);
    let created: Vec<_> = files
        .iter()
        .map(|f| senders.created_in(f, &index))
        .collect();
    let consumed: Vec<Vec<Option<String>>> = files
        .iter()
        .map(|f| {
            let classes = f.raw_message_edges.iter().map(|e| handled(e));
            classes.map(|c| Some(qualified(c?, f, &index))).collect()
        })
        .collect();
    let sent = created.iter().flatten().map(|(_, class)| class).collect();
    let queues = queues(sent, consumed.iter().flatten().flatten().collect(), &index);
    let edges: Vec<Vec<_>> = (created.iter().zip(files.iter()))
        .map(|(created, file)| {
            let edge = |(call, class): &(&ParsedCallStatement, String)| {
                let edge = event_producer(&call.metadata, &file.file_path, &queues[class]);
                Sited::at(call, edge)
            };
            created.iter().map(edge).collect()
        })
        .collect();
    for ((file, consumed), new) in files.iter_mut().zip(&consumed).zip(edges) {
        for (edge, class) in file.raw_message_edges.iter_mut().zip(consumed) {
            if let Some(class) = class {
                edge.destination = queues[class].clone();
                edge.queue = Some(format!("\"{}\"", queues[class]));
            }
        }
        file.raw_message_edges.extend(new);
    }
}

/// The class `E` as written, if `edge` is that of a `MessageHandler<E>`: only there the class is
/// also the function.
fn handled(edge: &MessageEdge) -> Option<&str> {
    let is_handler = edge.protocol == CommunicationProtocol::RabbitMq
        && edge.role == MessageRole::Consumer
        && edge.handler.as_ref() == Some(&edge.function_name);
    // All `Envelope<..>` are one class.
    let class = Some(edge.destination.as_str()).filter(|_| is_handler);
    class.filter(|class| !class.contains('<'))
}

/// Class -> name of its queue: the simple name, or the qualified one if the project has different
/// classes of that name. Services often copy an event class into a package of their own, so two
/// classes are different only if one module has both, or if one of them is sent and handled.
fn queues(
    sent: BTreeSet<&String>,
    handled: BTreeSet<&String>,
    index: &TypeIndex,
) -> BTreeMap<String, String> {
    let mut by_name: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
    for class in sent.union(&handled) {
        let simple = class.rsplit('.').next().unwrap_or(class);
        by_name.entry(simple).or_default().push(class);
    }
    let mut queues = BTreeMap::new();
    for (simple, classes) in by_name {
        // One from outside may be named after the wrong wildcard import.
        let declared = classes.iter().filter(|c| index.contains_key(**c)).count();
        let mut modules = BTreeSet::new();
        let has_both = classes.iter().any(|class| {
            let files = index.get(*class).into_iter().flatten();
            let own: BTreeSet<&str> = files.map(|f| module_root(&f.file_path)).collect();
            own.into_iter().any(|module| !modules.insert(module))
        });
        let is_paired = classes
            .iter()
            .any(|c| sent.contains(c) && handled.contains(c));
        let differ = declared > 1 && (has_both || is_paired);
        for class in classes {
            let queue = if differ { class.as_str() } else { simple };
            queues.insert(class.clone(), queue.to_string());
        }
    }
    queues
}

fn is_main(file: &TypedFileRecord) -> bool {
    file.language == Language::Java && !Language::Java.is_test_path(&file.file_path)
}

/// Sent class -> modules that can use a function that sends it.
struct Senders<'a>(BTreeMap<String, BTreeSet<&'a str>>);

impl<'a> Senders<'a> {
    fn of(
        files: &'a [TypedFileRecord],
        java: &[&'a TypedFileRecord],
        index: &TypeIndex<'a>,
        is_named_by_class: impl Fn(&SentObject) -> bool,
    ) -> Self {
        // Only a few projects need it.
        let callers = OnceCell::new();
        let callers = || callers.get_or_init(|| Callers::new(files));
        let mut sent = Vec::new();
        for file in files.iter().filter(|f| is_main(f)) {
            let objects = file.declared_types.sent.iter();
            for object in objects.filter(|o| is_named_by_class(o)) {
                sent.push((file, object.class.clone()));
                if let Some((hash, at)) = &object.parameter {
                    sent.extend(passed(callers(), (file, hash, *at)));
                }
            }
        }
        let sent = sent.into_iter().map(|(f, c)| (f, qualified(&c, f, index)));
        let sent: Vec<_> = sent.filter(|(_, c)| index.contains_key(c)).collect();
        if sent.is_empty() {
            return Self(BTreeMap::new());
        }
        let imports = module_imports(java);
        let mut senders: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        for (file, class) in sent {
            let modules = connected(module_root(&file.file_path), &imports);
            senders.entry(class).or_default().extend(modules);
        }
        Self(senders)
    }

    /// The calls in `file` that create a sent object, with its class.
    fn created_in<'f>(
        &self,
        file: &'f TypedFileRecord,
        index: &TypeIndex,
    ) -> Vec<(&'f ParsedCallStatement, String)> {
        if self.0.is_empty() || !is_main(file) {
            return Vec::new();
        }
        let module = module_root(&file.file_path);
        let is_sent = |class: &String| {
            let mut types = with_supertypes(class, index).into_iter();
            types.any(|t| self.0.get(&t).is_some_and(|m| m.contains(module)))
        };
        let created = file.call_statements.iter().filter_map(|call| {
            let class = match split_receiver_and_name(&call.metadata.function_name)? {
                ("", name) => name.to_string(),
                (outer, name) => format!("{outer}.{name}"),
            };
            // A method has no such name.
            let class = qualified(&class, file, index);
            index.contains_key(&class).then_some((call, class))
        });
        created.filter(|(_, class)| is_sent(class)).collect()
    }
}

/// The classes that callers pass to the parameter `at` of the method `hash`, with their files.
fn passed<'a>(
    callers: &Callers<'a>,
    parameter: (&'a TypedFileRecord, &'a String, usize),
) -> Vec<(&'a TypedFileRecord, String)> {
    let mut pending = vec![parameter];
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    while let Some((file, hash, at)) = pending.pop() {
        let mut methods = file.callables.iter();
        let method = methods.find(|m| m.metadata.hash == *hash);
        let Some(method) = method.filter(|_| seen.insert((&file.file_path, hash, at))) else {
            continue;
        };
        for (file, call) in callers.calls_of(&method.metadata) {
            let call = &call.metadata;
            let argument = call.arguments.get(at).filter(|_| is_main(file));
            let hash = call.enclosing_function_hash.as_ref();
            let around = file
                .callables
                .iter()
                .find(|m| Some(&m.metadata.hash) == hash);
            let Some(argument) = argument else {
                continue;
            };
            for word in values(&argument.value, call, file) {
                let own = around.and_then(|m| {
                    let position = m.metadata.parameters.iter().position(|p| p.name == word)?;
                    Some((m, position))
                });
                let Some((m, at)) = own else {
                    found.push((file, word));
                    continue;
                };
                let class = m.metadata.parameters[at].datatype.clone();
                let class = class.unwrap_or_default();
                if CARRIERS.contains(&class.as_str()) {
                    pending.push((file, &m.metadata.hash, at));
                }
                found.push((file, class));
            }
        }
    }
    found
}

/// The classes that `expression`, an argument of `call`, creates or that its variables have, and
/// the names of other variables. A variable that does not tell its class stands for its value.
fn values(expression: &str, call: &CallStatement, file: &TypedFileRecord) -> Vec<String> {
    let scopes = [
        Scope::from_enclosing_function(call.enclosing_function_name.clone()),
        Scope::from_enclosing_class(call.enclosing_class_name.clone()),
    ];
    let mut pending = vec![expression];
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    while let Some(expression) = pending.pop() {
        for word in words(expression).filter(|w| seen.insert(w.to_string())) {
            if let Some(class) = word.strip_prefix(NEW) {
                found.push(class.to_string());
                continue;
            }
            let assigned = scopes.iter().find_map(|scope| {
                file.assignments.get(&AssignmentKey {
                    scope: scope.clone(),
                    variable_name: word.to_string(),
                })
            });
            match assigned {
                Some(a) if CARRIERS.contains(&a.variable_type.as_str()) => pending.push(&a.value),
                Some(a) if !a.variable_type.is_empty() => found.push(a.variable_type.clone()),
                _ => found.push(word.to_string()),
            }
        }
    }
    found
}

/// `write(new X(1), this.e, f.toJson(), g.id(), "h")` -> `write`, `new X`, `1`, `e`, `f`, `g.id`
fn words(expression: &str) -> impl Iterator<Item = &str> {
    let is_end = |c: char| !c.is_alphanumeric() && !matches!(c, '_' | '.');
    // ponytail: an escaped quote in a text ends it; read the syntax tree if that matters.
    let code = expression.split('"').step_by(2);
    let words = code.flat_map(move |mut rest| {
        std::iter::from_fn(move || {
            rest = rest.trim_start_matches(is_end);
            let start = if rest.starts_with(NEW) { NEW.len() } else { 0 };
            let end = rest[start..].find(is_end);
            let (word, after) = rest.split_at(end.map_or(rest.len(), |at| start + at));
            rest = after;
            (!word.is_empty()).then_some(word)
        })
    });
    words.map(|word| {
        let word = word.strip_prefix("this.").unwrap_or(word);
        let object = word.rsplit_once('.').filter(|(_, method)| converts(method));
        object.map_or(word, |(object, _)| object)
    })
}

/// Module -> modules whose types it imports, and the reverse.
type Imports<'a> = [BTreeMap<&'a str, BTreeSet<&'a str>>; 2];

fn module_imports<'a>(java: &[&'a TypedFileRecord]) -> Imports<'a> {
    let roots = java
        .iter()
        .map(|f| (&f.file_path, module_root(&f.file_path)));
    let roots: BTreeMap<&String, &str> = roots.collect();
    let mut imports = Imports::default();
    for (from, to) in import_edges(java) {
        if let (Some(from), Some(to)) = (roots.get(&from), roots.get(&to)) {
            imports[0].entry(*from).or_default().insert(*to);
            imports[1].entry(*to).or_default().insert(*from);
        }
    }
    imports
}

/// `module`, those that it uses and those that use it, also through others.
fn connected<'a>(module: &'a str, imports: &Imports<'a>) -> BTreeSet<&'a str> {
    let reached = imports.iter().flat_map(|next| {
        let mut seen = BTreeSet::new();
        let mut pending = vec![module];
        while let Some(module) = pending.pop() {
            if seen.insert(module) {
                pending.extend(next.get(module).into_iter().flatten());
            }
        }
        seen
    });
    reached.collect()
}
