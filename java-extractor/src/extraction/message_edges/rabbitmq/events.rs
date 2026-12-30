//! Which created objects are sent over RabbitMQ to a queue named after their class.
//!
//! A library that hands a message to the `MessageHandler<E>` of its class hides the queue from the
//! code that sends. So the producer of `E` is the code that creates one, if a function that sends
//! with a RabbitMQ client takes an `E` or a supertype (`payloads`), and if the module of
//! that function and that of the creating code can use each other.

use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
};

use models::{
    Argument, AssignmentKey, CallStatement, CommunicationProtocol, MessageEdge, MessageRole, Scope,
    ir::{
        language::Language,
        language_rules::FindCalls,
        project::{Sited, TypedFileRecord},
        syntax::SentObject,
    },
};

use super::{
    identification::event_producer,
    payloads::{converts, is_carrier},
};
use crate::{
    extraction::{
        calls::{targets::Callers, type_inference::infer_argument_type},
        endpoints::spring_data_rest::module_root,
        message_edges::eventuate_tram::delivery::{qualified, with_supertypes},
        type_imports::{TypeIndex, by_type, import_edges},
    },
    parsing::calls::split_receiver_and_name,
};

const NEW: &str = "new ";

/// Adds a producer for each created object that is sent.
pub(crate) fn resolve(files: &mut [TypedFileRecord]) {
    let handles = |f: &TypedFileRecord| {
        is_main(f) && f.raw_message_edges.iter().any(|e| handled(e).is_some())
    };
    let has_handlers = files.iter().any(handles);
    // Without handlers of a class, only the sender can tell that the queue is named after it.
    let is_named_by_class = |sent: &SentObject| has_handlers || sent.reads_class;
    let sends = |f: &TypedFileRecord| f.declared_types.sent.iter().any(is_named_by_class);
    if !files.iter().any(sends) {
        return;
    }
    let java = files.iter().filter(|f| is_main(f));
    let java: Vec<&TypedFileRecord> = java.collect();
    let index = by_type(&java);
    let senders = Senders::of(files, &java, &index, is_named_by_class);
    let created: Vec<Found> = found(files, |f| senders.created_in(f, &index));
    let consumed: Vec<Found> = found(files, |f| {
        let classes = f.raw_message_edges.iter().map(|e| handled(e)).enumerate();
        classes
            .filter_map(|(at, c)| Some((at, qualified(c?, f, &index))))
            .collect()
    });
    let in_modules = |found: &[Found]| -> InModules {
        let found = found.iter();
        found
            .map(|f| (f.class.clone(), module_root(&files[f.file].file_path)))
            .collect()
    };
    let queues = queues(&in_modules(&created), &in_modules(&consumed), &index);
    for Found { file, at, class } in consumed {
        let edge = &mut files[file].raw_message_edges[at];
        edge.destination = queues[&class].clone();
        edge.queue = Some(format!("\"{}\"", queues[&class]));
    }
    for Found { file, at, class } in created {
        let file = &mut files[file];
        let call = &file.call_statements[at];
        let edge = event_producer(&call.metadata, &file.file_path, &queues[&class]);
        file.raw_message_edges.push(Sited::at(call, edge));
    }
}

/// A class at the call or message edge `at` of a file.
struct Found {
    file: usize,
    at: usize,
    class: String,
}

/// What `classes` finds in the files that are no tests.
fn found(
    files: &[TypedFileRecord],
    classes: impl Fn(&TypedFileRecord) -> Vec<(usize, String)>,
) -> Vec<Found> {
    let main = files.iter().enumerate().filter(|(_, f)| is_main(f));
    main.flat_map(|(file, record)| {
        let classes = classes(record).into_iter();
        classes.map(move |(at, class)| Found { file, at, class })
    })
    .collect()
}

/// The class `E` as written, if `edge` is that of a `MessageHandler<E>`: only there the class is
/// also the function.
fn handled(edge: &MessageEdge) -> Option<&str> {
    let is_handler = edge.protocol == CommunicationProtocol::RabbitMq
        && edge.role == MessageRole::Consumer
        && edge.handler.as_ref() == Some(&edge.function_name);
    // All `Envelope<..>` are one class.
    let class = is_handler.then_some(edge.destination.as_str());
    class.filter(|class| !class.contains('<'))
}

/// Classes with the modules that send or handle them.
type InModules<'a> = BTreeSet<(String, &'a str)>;

/// Class -> name of its queue: the simple name, or the qualified one if the project has different
/// classes of that name. Services often copy an event class into a package of their own, so two
/// classes are different only if one module has both, or if one of them is sent by one module and
/// handled by another.
fn queues(sent: &InModules, handled: &InModules, index: &TypeIndex) -> BTreeMap<String, String> {
    let mut by_name: BTreeMap<&str, BTreeSet<&String>> = BTreeMap::new();
    for (class, _) in sent.union(handled) {
        let simple = class.rsplit('.').next().unwrap_or(class);
        by_name.entry(simple).or_default().insert(class);
    }
    let sending: BTreeSet<&String> = sent.iter().map(|(class, _)| class).collect();
    // A service that reads its own event tells nothing about the others.
    let elsewhere = handled.difference(sent).map(|(class, _)| class);
    let paired: BTreeSet<&String> = elsewhere.filter(|c| sending.contains(c)).collect();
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
        let is_paired = classes.iter().any(|c| paired.contains(*c));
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

    /// The calls in `file` that create a sent object, by index, with its class.
    fn created_in(&self, file: &TypedFileRecord, index: &TypeIndex) -> Vec<(usize, String)> {
        if self.0.is_empty() {
            return Vec::new();
        }
        let module = module_root(&file.file_path);
        let is_sent = |class: &String| {
            let mut types = with_supertypes(class, index).into_iter();
            types.any(|t| self.0.get(&t).is_some_and(|m| m.contains(module)))
        };
        let calls = file.call_statements.iter().enumerate();
        let created = calls.filter_map(|(at, call)| {
            let class = match split_receiver_and_name(&call.metadata.function_name)? {
                ("", name) => name.to_string(),
                (outer, name) => format!("{outer}.{name}"),
            };
            // A method has no such name.
            let class = qualified(&class, file, index);
            index.contains_key(&class).then_some((at, class))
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
            found.extend(cast_type(argument, call, file).map(|class| (file, class)));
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
                if is_carrier(&class) {
                    pending.push((file, &m.metadata.hash, at));
                }
                found.push((file, class));
            }
        }
    }
    found
}

/// `StockReserved` of `(StockReserved) event`: the type that `argument` does not have without a cast.
fn cast_type(argument: &Argument, call: &CallStatement, file: &TypedFileRecord) -> Option<String> {
    let mut uncast = Argument {
        datatype: None,
        ..argument.clone()
    };
    let (function, class) = (&call.enclosing_function_name, &call.enclosing_class_name);
    infer_argument_type(&mut uncast, function, class, &file.assignments);
    let datatype = argument.datatype.clone();
    datatype.filter(|_| argument.datatype != uncast.datatype)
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
        // `new StockReserved(order)` is another object, `new Envelope<>(order)` has it.
        let created = expression
            .strip_prefix(NEW)
            .and_then(|e| e.split('(').next());
        if let Some(class) = created.filter(|class| !class.contains('<')) {
            found.push(class.trim().to_string());
            continue;
        }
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
                // Without a value it is a parameter.
                Some(a) if a.value.is_empty() => found.push(word.to_string()),
                Some(a) if is_carrier(&a.variable_type) || a.value.starts_with(NEW) => {
                    pending.push(&a.value);
                }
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

/// The modules that run together with `module`: all that its users use, also through others.
fn connected<'a>(module: &'a str, [uses, users]: &Imports<'a>) -> BTreeSet<&'a str> {
    let reach = |from: BTreeSet<&'a str>, next: &BTreeMap<&'a str, BTreeSet<&'a str>>| {
        let mut pending: Vec<&str> = from.into_iter().collect();
        let mut seen = BTreeSet::new();
        while let Some(module) = pending.pop() {
            if seen.insert(module) {
                pending.extend(next.get(module).into_iter().flatten());
            }
        }
        seen
    };
    reach(reach(BTreeSet::from([module]), users), uses)
}
