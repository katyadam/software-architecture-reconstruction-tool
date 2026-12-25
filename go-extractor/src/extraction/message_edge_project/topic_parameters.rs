//! Kafka topics that a function takes as a parameter: `func Send(p sarama.SyncProducer, topic
//! string)`. Each caller gives an edge of its own, which belongs to the caller's file (#130).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use models::ir::{language::Language, language_rules::ProjectFiles, project::TypedFileRecord};
use models::{
    CommunicationProtocol, MessageEdge, Namespace, ParsedCallStatement, ParsedCallable, Scope,
};
use statix::strings::unquote;

use super::{
    FileSnapshot, Invocation,
    callers::{Call, Callers, directory, enclosing, is_named},
    resolution::{MAX_RESOLUTION_DEPTH, resolve_declared_edge, resolve_edge},
    snapshot_for,
    values::{constructor_field_value, method_receiver_name},
};
use crate::extraction::{
    kafka_message_edges::{FIELDS, identify_message_edges},
    source_form::{merged_source_bindings, source_call},
};

/// Import paths of the Kafka clients, without a version.
const LIBRARIES: &[&str] = &[
    "github.com/IBM/sarama",
    "github.com/Shopify/sarama",
    "github.com/confluentinc/confluent-kafka-go",
    "github.com/segmentio/kafka-go",
    "github.com/twmb/franz-go",
    "gopkg.in/Shopify/sarama",
];
/// Client methods that take topics, but no value of a library type.
const TOPIC_METHODS: &[&str] = &[
    "Consume",
    "ConsumePartition",
    "Subscribe",
    "SubscribeTopics",
];
/// With the index of a parameter it stands for its name, which could be any text.
const PARAMETER: char = '$';

#[derive(Default)]
pub(super) struct Topics {
    /// Path and hash of the functions whose topics are known from their callers.
    resolved: HashSet<(String, String)>,
    /// By file path.
    edges: HashMap<String, Vec<MessageEdge>>,
}

impl Topics {
    /// Adds the edges. What such a function gave by itself, the name of a variable, is no topic.
    pub(super) fn apply(mut self, files: &mut [TypedFileRecord]) {
        for file in files {
            let path = &file.file_path;
            file.raw_message_edges.retain(|edge| {
                edge.protocol != CommunicationProtocol::Kafka
                    || !edge.topic.as_deref().is_some_and(is_variable)
                    || !self
                        .resolved
                        .contains(&(path.clone(), edge.function_hash.clone()))
            });
            let mut edges = self.edges.remove(path).unwrap_or_default();
            // The name of the wrapper may have told the same.
            edges.retain(|new| {
                let mut known = file.raw_message_edges.iter();
                !known.any(|edge| {
                    edge.role == new.role
                        && edge.topic == new.topic
                        && edge.function_hash == new.function_hash
                })
            });
            file.raw_message_edges
                .extend(edges.into_iter().map(Into::into));
        }
    }
}

/// `read` gives a file's text, for `go.mod`.
pub(super) fn resolve(files: &[TypedFileRecord], read: impl Fn(&Path) -> Option<String>) -> Topics {
    let go = files.iter().filter(|file| file.language == Language::Go);
    let using = go.filter(|file| file.imports.iter().any(|i| is_library(&i.orig_module)));
    let open: Vec<_> = using
        .flat_map(|file| {
            let calls = file.call_statements.iter();
            calls.flat_map(move |call| open_edges(call, file))
        })
        .collect();
    let mut topics = Topics::default();
    if open.is_empty() {
        return topics;
    }
    let project = ProjectFiles::new(files.iter().map(|f| f.file_path.as_str()));
    let mut walk = Walk {
        callers: Callers::new(files, &project, read),
        packages: HashMap::new(),
    };
    for (edge, (file, call, function)) in open {
        let receiver = call.metadata.function_name.rsplit_once('.');
        let library = receiver.and_then(|(of, _)| walk.callers.library(of, file, function));
        if library.is_some_and(|library| !is_library(library)) {
            continue;
        }
        for found in walk.follow(&edge, function, file, &mut Vec::new()) {
            let wrapper = (file.file_path.clone(), edge.function_hash.clone());
            topics.resolved.insert(wrapper);
            let edges = topics.edges.entry(found.file_path.clone()).or_default();
            if !edges.contains(&found) {
                edges.push(found);
            }
        }
    }
    topics
}

fn is_library(module: &str) -> bool {
    LIBRARIES.iter().any(|library| {
        let rest = module.strip_prefix(library);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '.']))
    })
}

/// Edges of a call of a Kafka client whose topic the function gets from outside: a parameter, or
/// a field of the receiver.
fn open_edges<'a>(
    call: &'a ParsedCallStatement,
    file: &'a TypedFileRecord,
) -> Vec<(MessageEdge, Call<'a>)> {
    let Some(callable) = enclosing(call, file).filter(|_| uses_library(call, file)) else {
        return Vec::new();
    };
    let parameters = &callable.metadata.parameters;
    let scope = Scope::Function(callable.metadata.signature.clone());
    let mut scope = merged_source_bindings(&file.assignments, &scope);
    for (at, parameter) in parameters.iter().enumerate() {
        let name = &parameter.name;
        if scope.get(name).is_none_or(|value| value == name) {
            scope.insert(name.clone(), format!("{PARAMETER}{at}"));
        }
    }
    let edges = identify_message_edges(&source_call(call), &file.file_path, &scope, true);
    let open = edges.into_iter().filter_map(|mut edge| {
        let topic = edge.topic.as_deref()?;
        if let Some(at) = topic.strip_prefix(PARAMETER) {
            let parameter = parameters.get(at.parse::<usize>().ok()?)?;
            edge.topic = Some(parameter.name.clone());
        } else if !of_receiver(topic, callable) {
            return None;
        }
        Some((edge, (file, call, callable)))
    });
    open.collect()
}

/// Whether the function, or the type of an argument, comes from a Kafka client.
fn uses_library(call: &ParsedCallStatement, file: &TypedFileRecord) -> bool {
    let of_library = |name: &str| {
        let package = name
            .trim_start_matches(['&', '*', '[', ']'])
            .split_once('.');
        let mut imports = file.imports.iter();
        package.is_some_and(|(package, _)| {
            imports.any(|i| is_named(i, package) && is_library(&i.orig_module))
        })
    };
    let function = call.metadata.function_name.as_str();
    let method = function.rsplit('.').next().unwrap_or(function);
    let mut literals = call.metadata.arguments.iter();
    of_library(function)
        || TOPIC_METHODS.contains(&method)
        || literals.any(|a| {
            a.value
                .split_once(FIELDS)
                .is_some_and(|(name, _)| of_library(name))
        })
}

/// Whether `topic` is only the name of a Go variable, which no other file can know.
fn is_variable(topic: &str) -> bool {
    topic.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && topic.chars().all(|c| c.is_alphanumeric() || c == '_')
}

struct Walk<'a> {
    callers: Callers<'a>,
    /// The files of the package directories visited.
    packages: HashMap<PathBuf, Vec<FileSnapshot>>,
}

impl<'a> Walk<'a> {
    /// `edge` of `function`, once per caller, with the topic that the caller gives.
    fn follow(
        &mut self,
        edge: &MessageEdge,
        function: &'a ParsedCallable,
        file: &TypedFileRecord,
        path: &mut Vec<String>,
    ) -> Vec<MessageEdge> {
        let id = format!("{}:{}", file.file_path, function.metadata.signature);
        let topic = edge.topic.as_deref().unwrap_or_default();
        // `topic = prefix + topic`: what a caller gives is not what the client gets.
        let is_changed = file.declared_types.assigned.contains(topic);
        if is_changed || path.len() > MAX_RESOLUTION_DEPTH || path.contains(&id) {
            return Vec::new();
        }
        path.push(id);
        let mut found = Vec::new();
        for (edge, function) in self.constructed(edge, function, file) {
            let is_open = edge.topic.as_deref().is_some_and(is_variable);
            for (caller, call, within) in self.callers.of(function, file, is_open) {
                for edge in self.bind(&edge, function, file, (caller, call, within)) {
                    let further = match is_name_here(&edge, within) {
                        true => Vec::new(),
                        false => self.follow(&edge, within, caller, path),
                    };
                    if further.is_empty() && is_topic(&edge, within) {
                        found.push(edge);
                    }
                    found.extend(further);
                }
            }
        }
        path.pop();
        found
    }
    /// `edge` with the function that takes its topic: for a field of the receiver, each
    /// constructor that sets the field from a parameter.
    fn constructed(
        &self,
        edge: &MessageEdge,
        function: &'a ParsedCallable,
        file: &TypedFileRecord,
    ) -> Vec<(MessageEdge, &'a ParsedCallable)> {
        let topic = edge.topic.as_deref().unwrap_or_default();
        let (Some((_, selector)), Namespace::Class(class)) = (
            topic
                .split_once('.')
                .filter(|_| of_receiver(topic, function)),
            &function.metadata.namespace,
        ) else {
            return vec![(edge.clone(), function)];
        };
        let (field, rest) = selector.split_at(selector.find('.').unwrap_or(selector.len()));
        let functions = self.callers.files_in(directory(file));
        let constructors = functions.flat_map(|file| &file.callables);
        let constructors = constructors.filter(|c| c.metadata.name.starts_with("New"));
        let set = constructors.filter_map(|constructor| {
            let value = constructor_field_value(constructor, class, field)?.pop()?;
            let root = value.split('.').next()?;
            let mut parameters = constructor.metadata.parameters.iter();
            parameters.any(|p| p.name == root).then(|| {
                let topic = Some(format!("{value}{rest}"));
                let edge = edge.clone();
                (MessageEdge { topic, ..edge }, constructor)
            })
        });
        set.collect()
    }

    /// `edge` of `function` with the values that `call` gives.
    fn bind(
        &mut self,
        edge: &MessageEdge,
        function: &ParsedCallable,
        file: &TypedFileRecord,
        (caller, call, within): Call<'a>,
    ) -> Vec<MessageEdge> {
        for dir in [directory(file), directory(caller)] {
            let files = self.callers.files_in(dir);
            let package = self.packages.entry(dir.to_path_buf());
            package.or_insert_with(|| files.map(|f| FileSnapshot::new(f, None)).collect());
        }
        let package = |file| {
            self.packages
                .get(directory(file))
                .map_or(&[][..], Vec::as_slice)
        };
        let (own, callers) = (package(file), package(caller));
        let Some(source) = snapshot_for(callers, &caller.file_path) else {
            return Vec::new();
        };
        let arguments = &call.metadata.arguments;
        let call = &source_call(call);
        let invocation = Invocation { call, file: source };
        // Values of the same name elsewhere in the project are no evidence.
        let known = HashMap::new();
        let bound = resolve_edge(edge, function, &invocation, own, &known);
        // Now an edge of the caller, whose settings and imports give the topic.
        let bound = bound.into_iter().map(|edge| MessageEdge {
            function_name: within.metadata.signature.clone(),
            function_hash: within.metadata.hash.clone(),
            call_arguments: arguments.clone(),
            ..edge
        });
        bound
            .flat_map(|edge| {
                let mut own = resolve_declared_edge(&edge, within, source, callers, &known);
                if of_receiver(edge.topic.as_deref().unwrap_or_default(), within) {
                    // A name that the constructor gives means nothing here.
                    own.retain(|edge| is_topic(edge, within));
                }
                if own.is_empty() { vec![edge] } else { own }
            })
            .collect()
    }
}

/// Whether `topic` is a field of the receiver of `function`.
fn of_receiver(topic: &str, function: &ParsedCallable) -> bool {
    let root = topic.split_once('.').map(|(root, _)| root);
    root.is_some() && root == method_receiver_name(function)
}

/// Whether the topic of `edge` is a selector such as `config.Topic`, which only the file of
/// `function` can read: neither its receiver nor a parameter.
fn is_name_here(edge: &MessageEdge, function: &ParsedCallable) -> bool {
    let topic = edge.topic.as_deref().unwrap_or_default();
    let mut parameters = function.metadata.parameters.iter();
    topic.split_once('.').is_some_and(|(root, _)| {
        unquote(topic).is_none()
            && !of_receiver(topic, function)
            && !parameters.any(|p| p.name == root)
    })
}

/// Whether the topic of `edge` is a value or a setting, also outside of `function`.
fn is_topic(edge: &MessageEdge, function: &ParsedCallable) -> bool {
    let topic = edge.topic.as_deref().unwrap_or_default();
    let is_expression = |c: char| "\"`{}[]+".contains(c) || c.is_whitespace();
    let is_unknown = is_variable(topic)
        || of_receiver(topic, function)
        || topic.ends_with(')')
        || topic.contains(is_expression);
    topic.contains(char::is_alphanumeric) && (unquote(topic).is_some() || !is_unknown)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use models::ir::project::TypedFileRecord;

    use super::resolve;
    use crate::extraction::extract_syntactic;

    const EVENTS: &str = "package events\n\nimport \"github.com/IBM/sarama\"\n\n\
        func Send(p sarama.AsyncProducer, topic string) {\n\
        msg := &sarama.ProducerMessage{Topic: topic}\n\tp.Input() <- msg\n}\n\n\
        func Later(p sarama.AsyncProducer, topic string) {\n\tSend(p, topic)\n}\n";

    /// Path and topic of the edges that callers of `events` get.
    fn topics(events: &str, callers: &[(&str, &str)]) -> Vec<(String, String)> {
        let main = |body: &str| {
            format!(
                "package main\n\nimport \"shop/events\"\n\nfunc run(name string) {{\n{body}\n}}\n"
            )
        };
        let mut files = vec![("p/events/e.go".to_string(), events.to_string())];
        files.extend(
            callers
                .iter()
                .map(|(dir, body)| (format!("p/{dir}/m.go"), main(body))),
        );
        let files: Vec<TypedFileRecord> = files
            .iter()
            .map(|(path, code)| extract_syntactic(code, path).unwrap().into())
            .collect();
        let go_mod = |path: &Path| (path == Path::new("p/go.mod")).then(|| "module shop\n".into());
        let edges = resolve(&files, go_mod).edges.into_values().flatten();
        let mut found: Vec<_> = edges
            .map(|e| (e.file_path, e.topic.unwrap_or_default()))
            .collect();
        found.sort();
        found
    }

    fn found(path: &str, topic: &str) -> (String, String) {
        (path.to_string(), topic.to_string())
    }

    #[test]
    fn each_caller_keeps_its_topic() {
        let callers = [
            ("a", "events.Send(nil, \"orders\")"),
            ("b", "go func() {\nevents.Later(nil, \"payments\")\n}()"),
        ];
        let want = [
            found("p/a/m.go", "\"orders\""),
            found("p/b/m.go", "\"payments\""),
        ];
        assert_eq!(topics(EVENTS, &callers), want);
    }

    #[test]
    fn only_a_known_topic_of_the_function_itself_counts() {
        let none = [
            ("a", "events.Send(nil, name)"),
            ("b", "events.Send(nil, other())"),
            ("c", "events := mine()\nevents.Send(nil, \"orders\")"),
            ("d", "other.Send(nil, \"orders\")"),
        ];
        assert!(topics(EVENTS, &none).is_empty());
    }

    #[test]
    fn a_record_of_another_library_is_none() {
        let events = EVENTS.replace("&sarama.ProducerMessage", "&Record");
        assert!(topics(&events, &[("a", "events.Send(nil, \"orders\")")]).is_empty());
    }

    #[test]
    fn constructor_parameter_and_writer_literal() {
        let events = "package events\n\nimport \"github.com/segmentio/kafka-go\"\n\n\
            type Bus struct {\n\ttopic string\n}\n\n\
            func NewBus(topic string) *Bus {\n\treturn &Bus{topic: topic}\n}\n\n\
            func (b *Bus) Send(w *kafka.Writer) {\n\
            w.WriteMessages(nil, kafka.Message{Topic: b.topic})\n}\n\n\
            func Writer(name string) *kafka.Writer {\n\treturn &kafka.Writer{Topic: name}\n}\n";
        let callers = [
            ("a", "events.NewBus(\"orders\")"),
            ("b", "events.Writer(\"stock\")"),
        ];
        let want = [
            found("p/a/m.go", "\"orders\""),
            found("p/b/m.go", "\"stock\""),
        ];
        assert_eq!(topics(events, &callers), want);
    }
}
