use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use models::{
    CallStatement, CommunicationProtocol, MessageEdge, MessageRole, ParsedCallable,
    assignments::{Assignment, AssignmentKey},
    ir::{
        language::Language,
        language_rules::ProjectFiles,
        project::{Sited, TypedFileRecord},
    },
    source_code::SourceSpan,
};

mod ambiguous_names;
pub(super) mod callers;
mod definitions;
mod grpc_packages;
mod grpc_provenance;
mod grpc_stubs;
mod imported_packages;
mod list_items;
mod loop_keys;
mod method_values;
mod open_keys;
mod resolution;
mod struct_fields;
mod topic_parameters;
mod values;
mod wrapped_literals;
mod wrappers;

use ambiguous_names::is_ambiguous;
use grpc_stubs::{GeneratedCalls, RESOLVED};
use wrappers::{called, wrappers};

use super::{
    project_types::{project::Project, types::Struct},
    shared::package_path,
    source_form::source_call,
    without_arguments,
};
use imported_packages::ImportedPackages;

/// Replaces Go message edges with concrete variants derived from project call
/// sites, then drops gRPC producers whose service the project never proves.
pub(super) fn resolve_message_edges(files: &mut [TypedFileRecord]) {
    // Each step looks for the same `go.mod` files.
    let texts = RefCell::new(HashMap::<PathBuf, Option<String>>::new());
    let read = |path: &Path| {
        let mut texts = texts.borrow_mut();
        let text = texts.entry(path.to_path_buf());
        text.or_insert_with(|| std::fs::read_to_string(path).ok())
            .clone()
    };
    let generated = GeneratedCalls::find(files, read);
    let originals = wrapped_literals::unwrap(files, read);
    generated.apply(files);
    definitions::bind(files, read);
    let topics = topic_parameters::resolve(files, read);
    let snapshots = snapshots(files, &generated.remote, read);
    resolve_variants(files, &snapshots);
    topics.apply(files);
    definitions::bind(files, read);
    wrapped_literals::restore(files, originals);
    grpc_provenance::drop_unproven_producers(files);
    name_own_files(files);
}

/// An edge names the file of its caller, whose service sends it. A caller in the same package
/// belongs to the same service: then the edge names the file of its function. Kafka edges belong
/// to the caller. Runs last: until then the file tells what the names in the fields mean.
fn name_own_files(files: &mut [TypedFileRecord]) {
    for file in files.iter_mut().filter(|f| f.language == Language::Go) {
        let package = package_path(&file.file_path);
        for edge in &mut file.raw_message_edges {
            let is_own = package_path(&edge.file_path) == package;
            if is_own && edge.protocol != CommunicationProtocol::Kafka {
                edge.file_path = file.file_path.clone();
            }
        }
    }
}

fn resolve_variants(files: &mut [TypedFileRecord], snapshots: &[FileSnapshot]) {
    for file in files
        .iter_mut()
        .filter(|file| file.language == Language::Go)
    {
        let Some(source) = snapshot_for(snapshots, &file.file_path) else {
            continue;
        };
        let variants = |edge: MessageEdge| {
            let Some(callable) = source
                .callables
                .iter()
                .find(|callable| callable.metadata.hash == edge.function_hash)
            else {
                return vec![edge];
            };
            let known_values = values::known_values_for_source(snapshots, &source.file_path);
            let declared = resolution::resolve_declared_edge(
                &edge,
                callable,
                source,
                snapshots,
                &known_values,
            );
            if (edge.role != MessageRole::Producer && callable.metadata.name.starts_with("New"))
                || is_ambiguous(&declared, callable, source, snapshots)
            {
                return declared;
            }
            let resolved = resolve_calls(
                &edge,
                &declared,
                (callable, source),
                snapshots,
                &known_values,
            );
            if resolved.is_empty() {
                declared
            } else {
                resolved
            }
        };
        let edges = file.raw_message_edges.iter().flat_map(|edge| {
            let found = loop_keys::with_keys(edge, source).into_iter();
            let at_call = |item| Sited {
                item: open_keys::finished(item),
                offset: edge.offset,
            };
            found.flat_map(&variants).map(at_call).collect::<Vec<_>>()
        });
        file.raw_message_edges = edges.collect();
    }
}

/// The edges of `declared`, made from `edge` in `callable` of `source`, for each call of it.
fn resolve_calls(
    edge: &MessageEdge,
    declared: &[MessageEdge],
    (callable, source): (&ParsedCallable, &FileSnapshot),
    snapshots: &[FileSnapshot],
    known_values: &HashMap<String, Vec<String>>,
) -> Vec<MessageEdge> {
    let mut resolved = Vec::new();
    // By call, for the values that its other arguments can have.
    let mut known = HashMap::<_, Vec<MessageEdge>>::new();
    for invocation in matching_calls(edge, callable, source, snapshots) {
        let span = &invocation.call.source_span;
        let place = (&invocation.file.file_path, span.start_byte, span.end_byte);
        let known = known.entry(place).or_default();
        let mut found = Vec::new();
        for edge in declared {
            found.extend(resolution::resolve_invocation(
                edge,
                callable,
                invocation,
                snapshots,
                known_values,
                0,
                &mut HashSet::new(),
            ));
        }
        found.retain(|edge| !known.contains(&without_arguments(edge)));
        known.extend(found.iter().map(without_arguments));
        resolved.append(&mut found);
    }
    resolved
}

/// `remote`: by file, the calls that run in another service. `read` gives a file's text, for
/// `go.mod`.
fn snapshots(
    files: &[TypedFileRecord],
    remote: &HashMap<usize, HashSet<usize>>,
    read: impl Fn(&Path) -> Option<String>,
) -> Vec<FileSnapshot> {
    let go = || files.iter().filter(|file| file.language == Language::Go);
    let project = ProjectFiles::new(go().map(|file| file.file_path.as_str()));
    let records: Vec<_> = go().collect();
    let packages = ImportedPackages::new(&records, &project, &read);
    let types = Project::new(&records, &project, &read);
    let wrappers = wrappers(&records);
    let all = files.iter().enumerate();
    let go = all.filter(|(_, file)| file.language == Language::Go);
    go.enumerate()
        .map(|(own, (at, file))| {
            let mut snapshot = FileSnapshot::new(file, remote.get(&at));
            snapshot.imported = packages.of(file);
            let calls = snapshot.calls.iter();
            let calls = calls.filter(|call| wrappers.contains(called(&call.function_name)));
            // A call has an entry for each of its values.
            let spans: HashSet<_> = calls.map(|call| call.source_span.clone()).collect();
            let declaring = |span: SourceSpan| Some((span.clone(), types.owner(own, &span)?));
            snapshot.declaring = spans.into_iter().filter_map(declaring).collect();
            snapshot.loops = types.loops(own);
            snapshot
        })
        .collect()
}

pub(super) struct FileSnapshot {
    pub(super) file_path: String,
    /// Directories of the project packages it imports; empty if only one package is looked at.
    imported: HashSet<PathBuf>,
    pub(super) callables: Vec<ParsedCallable>,
    /// Arguments are in source form.
    pub(super) calls: Vec<CallStatement>,
    pub(super) assignments: HashMap<AssignmentKey, Assignment>,
    /// By place of a call, what declares the function it runs, if that is sure.
    declaring: HashMap<SourceSpan, Struct>,
    loops: loop_keys::Loops,
    /// Names of the functions that only dead code of the file calls.
    dropped: HashSet<String>,
    open_calls: OnceCell<open_keys::OpenCalls>,
}

#[derive(Clone, Copy)]
pub(super) struct Invocation<'a> {
    pub(super) call: &'a CallStatement,
    pub(super) file: &'a FileSnapshot,
}

impl FileSnapshot {
    /// Retains the call, callable, and assignment metadata needed for project resolution. A
    /// `remote` call runs no function of the project here.
    fn new(file: &TypedFileRecord, remote: Option<&HashSet<usize>>) -> Self {
        let is_local = |at: &usize| remote.is_none_or(|remote| !remote.contains(at));
        let calls = file.call_statements.iter().enumerate();
        Self {
            file_path: file.file_path.clone(),
            imported: HashSet::new(),
            callables: file.callables.clone(),
            calls: calls
                .filter(|(at, _)| is_local(at))
                .map(|(_, call)| source_call(call))
                .collect(),
            assignments: file.assignments.clone(),
            declaring: HashMap::new(),
            loops: HashMap::new(),
            dropped: file.declared_types.dropped_calls.clone(),
            open_calls: OnceCell::new(),
        }
    }
}

/// Finds the snapshot belonging to a known project file.
pub(super) fn snapshot_for<'a>(
    files: &'a [FileSnapshot],
    file_path: &str,
) -> Option<&'a FileSnapshot> {
    files.iter().find(|file| file.file_path == file_path)
}

/// Finds calls to a callable from its own package or an importing Go package. For an edge that
/// is only guessed, a method name that the project declares once is enough.
pub(super) fn matching_calls<'a>(
    edge: &MessageEdge,
    callable: &'a ParsedCallable,
    target_file: &FileSnapshot,
    files: &'a [FileSnapshot],
) -> Vec<Invocation<'a>> {
    let own = Struct::of(callable);
    let is_named = |Invocation { call, .. }: &Invocation| {
        called(&call.function_name) == callable.metadata.name
            && call.arguments.len() == callable.metadata.parameters.len()
    };
    let can_run = |Invocation { call, file }: &Invocation| {
        let declaring = file.declaring.get(&call.source_span);
        declaring.is_none_or(|declaring| *declaring == own)
    };
    let calls_in =
        |file: &'a FileSnapshot| file.calls.iter().map(move |call| Invocation { call, file });
    let is_near = |file: &&FileSnapshot| package_matches(file, target_file);
    let calls = files.iter().filter(is_near).flat_map(calls_in);
    let calls: Vec<_> = calls.filter(is_named).collect();
    // The real callers are known: another call of the name is none.
    let is_dropped = |file: &FileSnapshot| {
        file.dropped.contains(&callable.metadata.name) && package_matches(file, target_file)
    };
    if !calls.is_empty()
        || files.iter().any(is_dropped)
        || edge.destination.starts_with(RESOLVED)
        || !matches!(callable.metadata.namespace, models::Namespace::Class(_))
    {
        return calls.into_iter().filter(can_run).collect();
    }
    let matching_definitions = files
        .iter()
        .flat_map(|file| &file.callables)
        .filter(|candidate| candidate.metadata.name == callable.metadata.name)
        .count();
    if matching_definitions != 1 {
        return Vec::new();
    }
    let calls = files.iter().flat_map(calls_in).filter(is_named);
    calls.filter(can_run).collect()
}

/// Checks whether a caller belongs to or imports the callable's package.
fn package_matches(caller: &FileSnapshot, target_file: &FileSnapshot) -> bool {
    let package = package_path(&target_file.file_path);
    package_path(&caller.file_path) == package || caller.imported.contains(Path::new(&package))
}

#[cfg(test)]
mod tests {
    use super::resolve_message_edges;
    use crate::extraction::{extract_syntactic, identify};

    /// Two sibling functions bind `payment` differently; neither binding is visible in `Publish`.
    const SOURCE: &str = r#"
package service

import amqp "github.com/rabbitmq/amqp091-go"

func Create() {
    payment := Payment{Status: "PENDING"}
    save(payment)
}

func Update() {
    payment := ""
    save(payment)
}

func Publish(ch *amqp.Channel) {
    ch.Publish("payment.exchange", "payment.processed", false, false, nil)
}
"#;

    #[test]
    fn aliases_ignore_bindings_of_sibling_functions() {
        // Each extraction builds new maps, so map order varies between iterations.
        for _ in 0..50 {
            let record = extract_syntactic(SOURCE, "service.go").expect("Go source parses");
            let mut files = vec![models::ir::project::TypedFileRecord::from(record)];
            identify(&mut files[0]);
            resolve_message_edges(&mut files);

            let destinations = files[0]
                .raw_message_edges
                .iter()
                .map(|edge| (edge.exchange.as_deref(), edge.routing_key.as_deref()))
                .collect::<Vec<_>>();
            assert_eq!(
                destinations,
                [(Some("\"payment.exchange\""), Some("\"payment.processed\""))]
            );
        }
    }

    /// Role, exchange, routing key and queue of each edge of a function with `body`.
    fn edges(imports: &str, body: &str) -> Vec<String> {
        let code = format!("package main\n\n{imports}\n\nfunc run() {{\n{body}\n}}\n");
        let record = extract_syntactic(&code, "main.go").expect("Go source parses");
        let mut files = vec![models::ir::project::TypedFileRecord::from(record)];
        identify(&mut files[0]);
        resolve_message_edges(&mut files);
        let edges = files[0].raw_message_edges.iter();
        edges
            .map(|e| {
                let text = |field: &Option<String>| field.clone().unwrap_or("-".into());
                let (exchange, key) = (text(&e.exchange), text(&e.routing_key));
                format!("{:?} {exchange} {key} {}", e.role, text(&e.queue))
            })
            .collect()
    }

    const AMQP: &str = "import amqp \"github.com/streadway/amqp\"";

    #[test]
    fn queue_variable_is_the_declared_queue() {
        let body = |name: &str| {
            format!(
                "conn, err := amqp.Dial(\"amqp://mq\")\nch, err := conn.Channel()\nname := \"q1\"\n\
                 q, err := ch.QueueDeclare({name}, false, false, true, false, nil)\n\
                 ch.QueueBind(q.Name, \"a\", \"shop\", false, nil)\n\
                 ch.Consume(q.Name, \"\", true, false, false, false, nil)"
            )
        };
        for name in ["\"q1\"", "name"] {
            let want = [
                "QueueDeclaration - - \"q1\"",
                "Binding \"shop\" \"a\" \"q1\"",
                "Consumer - - \"q1\"",
            ];
            assert_eq!(edges(AMQP, &body(name)), want);
        }
        // The server picks the name.
        let want = ["Binding \"shop\" \"a\" \"\"", "Consumer - - \"\""];
        assert_eq!(edges(AMQP, &body("\"\"")), want);
    }

    #[test]
    fn queue_variable_passed_to_a_wrapper() {
        let body = "q, err := ch.QueueDeclare(\"q1\", false, false, true, false, nil)\nread(ch, q.Name)\n}\n\n\
                    func read(ch *amqp.Channel, name string) {\n\
                    ch.Consume(name, \"\", true, false, false, false, nil)";
        let want = ["QueueDeclaration - - \"q1\"", "Consumer - - \"q1\""];
        assert_eq!(edges(AMQP, body), want);
    }

    #[test]
    fn reused_queue_variable_is_the_queue_declared_before() {
        let declare = |name| format!("ch.QueueDeclare({name}, true, false, false, false, nil)\n");
        let consume = "ch.Consume(q.Name, \"\", true, false, false, false, nil)\n";
        let (first, second) = (declare("\"q1\""), declare("\"q2\""));
        let body = format!("q, err := {first}{consume}q, err = {second}{consume}");
        let edges = edges(AMQP, &body);
        assert_eq!(edges[1], "Consumer - - \"q1\"");
        assert_eq!(edges[3], "Consumer - - \"q2\"");
    }

    #[test]
    fn fields_of_one_list_item_stay_together() {
        let body = "for _, b := range []Bind{{Queue: \"q1\", Key: \"a\"}, {Queue: \"q2\", Key: \"b\"}} {\n\
                    ch.QueueBind(b.Queue, b.Key, \"shop\", false, nil)\n}";
        let want = [
            "Binding \"shop\" \"a\" \"q1\"",
            "Binding \"shop\" \"b\" \"q2\"",
        ];
        assert_eq!(edges(AMQP, body), want);
        // An unknown value stays with its item, and nested loops are independent.
        let unknown = body.replace("Key: \"a\"", "Key: other()");
        let got = edges(AMQP, &unknown);
        assert_eq!(got.len(), 2);
        assert!(
            got[0].contains("other()") && got[0].ends_with("\"q1\""),
            "{got:?}"
        );
        assert_eq!(got[1], want[1]);
        let nested = "for _, q := range []string{\"o.q1\", \"o.q2\"} {\n\
                      for _, k := range []string{\"o.a\", \"o.b\"} {\n\
                      ch.QueueBind(q, k, \"shop\", false, nil)\n}\n}";
        assert_eq!(edges(AMQP, nested).len(), 4);
        // Without field names the right pair is one of several.
        let positional = body.replace("Queue: ", "").replace("Key: ", "");
        assert!(edges(AMQP, &positional).contains(&want[0].to_string()));
    }

    #[test]
    fn queue_keeps_the_name_it_was_declared_with() {
        let body = "name := \"q1\"\nq, err := ch.QueueDeclare(name, true, false, false, false, nil)\n\
                    name = \"q2\"\nch.Consume(q.Name, \"\", true, false, false, false, nil)";
        assert_eq!(edges(AMQP, body)[1], "Consumer - - \"q1\"");
    }

    #[test]
    fn consumer_of_a_channel_from_another_package() {
        let consume = "ch.Consume(\"q\", \"\", true, false, false, false, nil)";
        let bound = format!("ch.QueueBind(\"q\", \"\", \"shop\", false, nil)\n{consume}");
        let want = ["Binding \"shop\" - \"q\"", "Consumer - - \"q\""];
        assert_eq!(edges("import \"svc/shared\"", &bound), want);
        assert!(edges("import \"svc/shared\"", consume).is_empty());
    }

    #[test]
    fn consume_with_context_has_the_queue_second() {
        let body = "ch.ConsumeWithContext(ctx, \"q\", \"\", true, false, false, false, nil)";
        assert_eq!(edges(AMQP, body), ["Consumer - - \"q\""]);
    }

    #[test]
    fn exchange_declaration_needs_a_known_type() {
        let declare = |kind: &str| {
            let body = format!("ch.ExchangeDeclare(\"x\", {kind}, true, false, false, false, nil)");
            edges(AMQP, &body)
        };
        let want = ["ExchangeDeclaration(Fanout) \"x\" - -"];
        assert_eq!(declare("\"fanout\""), want);
        assert_eq!(declare("amqp.ExchangeFanout"), want);
        assert!(declare("kind").is_empty());
        assert_eq!(declare("amqp.ExchangeHeaders").len(), 1);
        assert!(declare("fanout").is_empty());
        assert!(declare("cfg.fanout").is_empty());
        assert!(declare("\"x-delayed\"").is_empty());
    }
}
