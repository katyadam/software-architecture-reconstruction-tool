//! gRPC edges of generated names: calls on a client stub, whatever the variable or field is
//! called, server registrations, and grpc-gateway handlers, which call the service they
//! are registered for.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use models::grpc_stubs::strip_call;
use models::ir::{
    language::Language,
    language_rules::ProjectFiles,
    project::{Sited, TypedFileRecord},
};
use models::{
    CallStatement, CommunicationProtocol, MessageEdge, MessageRole, ParsedCallStatement, Scope,
};

use super::{
    grpc_packages::GrpcPackages,
    method_values::{Client, Syntax, method_value},
    struct_fields::Structs,
};
use crate::extraction::{
    at, grpc_message_edges, message_edge_strategies::identify_message_edges,
    source_form::merged_source_bindings,
};

/// Starts a destination whose service is known, as in the path of a gRPC request. It is
/// removed at the end of the project stage.
pub(super) const RESOLVED: char = '/';

const CLIENT: &str = "Client";
/// Suffix of a gateway registration and its number of arguments. `HandlerServer` calls the
/// server in the same process.
const GATEWAY_HANDLERS: &[(&str, usize)] = &[
    ("HandlerFromEndpoint", 4),
    ("HandlerClient", 3),
    ("Handler", 3),
];

/// The calls of generated names in a project.
pub(super) struct GeneratedCalls {
    /// File, the edges guessed for the call, the right one.
    edges: Vec<(usize, Vec<MessageEdge>, Sited<MessageEdge>)>,
    /// By file, the calls that run in another service.
    pub(super) remote: HashMap<usize, HashSet<usize>>,
}

impl GeneratedCalls {
    /// `read` gives a file's text, for `go.mod`.
    pub(super) fn find(files: &[TypedFileRecord], read: impl Fn(&Path) -> Option<String>) -> Self {
        let project = ProjectFiles::new(files.iter().map(|f| f.file_path.as_str()));
        let stubs = Stubs {
            packages: GrpcPackages::new(files, &project, &read),
            structs: Structs::new(files),
        };
        let mut edges = Vec::new();
        let mut remote = HashMap::<usize, HashSet<usize>>::new();
        let mut seen = HashSet::new();
        let go = files.iter().enumerate();
        for (file_at, file) in go.filter(|(_, f)| f.language == Language::Go) {
            let syntax = Syntax::new(file, &read);
            let mut variables = HashMap::new();
            for (call_at, call) in file.call_statements.iter().enumerate() {
                let function = &call.metadata.enclosing_function_name;
                let known = variables.entry(function).or_insert_with(|| {
                    let scope = function.clone().map_or(Scope::Global, Scope::Function);
                    merged_source_bindings(&file.assignments, &scope)
                });
                for edge in stubs.passed(call, file, known, &syntax) {
                    if seen.insert((file_at, at(call), edge.destination.clone())) {
                        edges.push((file_at, vec![], Sited::at(call, edge)));
                    }
                }
                let Some((role, destination)) = stubs.edge(call, file, known) else {
                    continue;
                };
                if role == MessageRole::Producer {
                    remote.entry(file_at).or_default().insert(call_at);
                }
                // The same call with another argument.
                if !seen.insert((file_at, at(call), destination.clone())) {
                    continue;
                }
                let path = &file.file_path;
                let edge = grpc_message_edges::edge(role, destination, &call.metadata, path);
                let guessed = identify_message_edges(file, call).into_iter();
                let guessed = guessed.filter(|e| e.protocol == CommunicationProtocol::Grpc);
                edges.push((file_at, guessed.collect(), Sited::at(call, edge)));
            }
        }
        Self { edges, remote }
    }

    /// Replaces the guessed edges.
    pub(super) fn apply(&self, files: &mut [TypedFileRecord]) {
        for (file_at, guessed, edge) in &self.edges {
            let edges = &mut files[*file_at].raw_message_edges;
            edges.retain(|e| !guessed.contains(&e.item));
            if !edges.iter().any(|e| e.item == edge.item) {
                edges.push(edge.clone());
            }
        }
    }
}

struct Stubs<'a> {
    packages: GrpcPackages<'a>,
    structs: Structs<'a>,
}

impl Stubs<'_> {
    fn edge(
        &self,
        call: &ParsedCallStatement,
        file: &TypedFileRecord,
        known: &HashMap<String, String>,
    ) -> Option<(MessageRole, String)> {
        let call = &call.metadata;
        let (receiver, method) = match call.function_name.rsplit_once('.') {
            Some((receiver, method)) => (Some(receiver), method),
            None => (None, call.function_name.as_str()),
        };
        if let Some((role, service)) = registration(method, call.arguments.len()) {
            let service = self.packages.service(receiver, method, service, file)?;
            return Some((role, format!("{RESOLVED}{service}")));
        }
        let service = self.stub(receiver?, call, file, known)?;
        let edge = format!("{RESOLVED}{service}/{method}");
        Some((MessageRole::Producer, edge))
    }

    /// The methods of client stubs that `call` gets as values, for other code to call, or that
    /// it calls by a variable.
    fn passed(
        &self,
        call: &ParsedCallStatement,
        file: &TypedFileRecord,
        known: &HashMap<String, String>,
        syntax: &Syntax<impl Fn(&Path) -> Option<String>>,
    ) -> Vec<MessageEdge> {
        let arguments = call.raw_arguments.iter().enumerate();
        let arguments = arguments.map(|(index, argument)| (Some(index), argument));
        let callee = Some((None, &call.metadata.function_name));
        let callee = callee.filter(|(_, name)| known.contains_key(*name));
        let found = arguments.chain(callee).filter_map(|(index, written)| {
            // Without a client of that name in the function, the syntax tells no other.
            let (receiver, _) = method_value(known.get(written).unwrap_or(written))?;
            self.stub(receiver, &call.metadata, file, known)?;
            let (client, method) = syntax.method(index, call)?;
            let service = match client {
                Client::Value(value) => self.made(&value, file),
                Client::Type(datatype) => self.typed(&datatype, file),
                Client::Field(field) => self.declared(&field, &call.metadata, file),
            }?;
            let destination = format!("{RESOLVED}{service}/{method}");
            let (role, path) = (MessageRole::Producer, &file.file_path);
            let mut edge = grpc_message_edges::edge(role, destination, &call.metadata, path);
            if index.is_some() {
                // The method gets other arguments than `call`.
                edge.call_arguments.clear();
            }
            Some(edge)
        });
        found.collect()
    }

    /// The service of the client stub `receiver`.
    fn stub(
        &self,
        receiver: &str,
        call: &CallStatement,
        file: &TypedFileRecord,
        known: &HashMap<String, String>,
    ) -> Option<String> {
        let value = known.get(receiver).map_or(receiver, String::as_str);
        let value = value.trim();
        if value.contains('(') {
            return self.made(value, file);
        }
        self.declared(value, call, file)
    }

    /// The service of `pb.NewOrdersClient(conn)`.
    fn made(&self, value: &str, file: &TypedFileRecord) -> Option<String> {
        let (qualifier, name) = qualified(constructor(value)?);
        let service = name.strip_prefix("New")?.strip_suffix(CLIENT)?;
        self.packages.service(qualifier, name, service, file)
    }

    /// The service of a parameter, or of a field of the receiver or of a parameter.
    fn declared(&self, name: &str, call: &CallStatement, file: &TypedFileRecord) -> Option<String> {
        let hash = call.enclosing_function_hash.as_ref()?;
        let mut callables = file.callables.iter();
        let callable = callables.find(|c| c.metadata.hash == *hash)?;
        let (datatype, file) = self.structs.type_of(name, callable, file)?;
        self.typed(datatype, file)
    }

    /// The service of the type `pb.OrdersClient`.
    fn typed(&self, datatype: &str, file: &TypedFileRecord) -> Option<String> {
        let (qualifier, name) = qualified(datatype.trim_start_matches('*'));
        self.packages
            .service(qualifier, name, name.strip_suffix(CLIENT)?, file)
    }
}

/// Role and service of a generated registration function.
fn registration(function: &str, arguments: usize) -> Option<(MessageRole, &str)> {
    let name = function.strip_prefix("Register")?;
    let gateway = GATEWAY_HANDLERS.iter().find_map(|(suffix, count)| {
        let service = name.strip_suffix(suffix)?;
        (arguments == *count).then_some((MessageRole::Producer, service))
    });
    let server = || Some((MessageRole::Consumer, name.strip_suffix("Server")?));
    gateway
        .or_else(server)
        .filter(|(_, service)| !service.is_empty())
}

/// `pb.NewOrdersClient` of `pb.NewOrdersClient(conn)`, if `value` is only that call.
fn constructor(value: &str) -> Option<&str> {
    let name = strip_call(value);
    (name.len() < value.len() && !name.contains(['(', '{'])).then_some(name)
}

/// `pb` and `NewOrdersClient` of `pb.NewOrdersClient`.
fn qualified(name: &str) -> (Option<&str>, &str) {
    match name.rsplit_once('.') {
        Some((qualifier, name)) => (Some(qualifier), name),
        None => (None, name),
    }
}
