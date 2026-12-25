//! gRPC edges of generated names: calls on a client stub, whatever the variable or field is
//! called, server registrations, and grpc-gateway handlers, which call the service they
//! are registered for.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use models::grpc_stubs::strip_call;
use models::ir::{language::Language, language_rules::ProjectFiles, project::TypedFileRecord};
use models::{
    CallStatement, CommunicationProtocol, MessageEdge, MessageRole, Namespace, ParsedCallStatement,
    ParsedCallable, Scope,
};

use super::{grpc_packages::GrpcPackages, values::method_receiver_name};
use crate::extraction::{
    grpc_message_edges, message_edge_strategies::identify_message_edges, shared::package_path,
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
    edges: Vec<(usize, Vec<MessageEdge>, MessageEdge)>,
    /// By file, the calls that run in another service.
    pub(super) remote: HashMap<usize, HashSet<usize>>,
}

impl GeneratedCalls {
    /// `read` gives a file's text, for `go.mod`.
    pub(super) fn find(files: &[TypedFileRecord], read: impl Fn(&Path) -> Option<String>) -> Self {
        let project = ProjectFiles::new(files.iter().map(|f| f.file_path.as_str()));
        let stubs = Stubs {
            packages: GrpcPackages::new(files, &project, read),
            structs: structs(files),
        };
        let mut edges = Vec::new();
        let mut remote = HashMap::<usize, HashSet<usize>>::new();
        let go = files.iter().enumerate();
        for (file_at, file) in go.filter(|(_, f)| f.language == Language::Go) {
            for (call_at, call) in file.call_statements.iter().enumerate() {
                let Some((role, destination)) = stubs.edge(call, file) else {
                    continue;
                };
                if role == MessageRole::Producer {
                    remote.entry(file_at).or_default().insert(call_at);
                }
                let path = &file.file_path;
                let edge = grpc_message_edges::edge(role, destination, &call.metadata, path);
                let guessed = identify_message_edges(file, call).into_iter();
                let guessed = guessed.filter(|e| e.protocol == CommunicationProtocol::Grpc);
                edges.push((file_at, guessed.collect(), edge));
            }
        }
        Self { edges, remote }
    }

    /// Replaces the guessed edges.
    pub(super) fn apply(&self, files: &mut [TypedFileRecord]) {
        for (file_at, guessed, edge) in &self.edges {
            let edges = &mut files[*file_at].raw_message_edges;
            edges.retain(|e| !guessed.contains(&e.item));
            if !edges.iter().any(|e| e.item == *edge) {
                edges.push(edge.clone().into());
            }
        }
    }
}

/// Package directory and name of a struct -> its file and the types of its fields.
type Structs<'a> = HashMap<(String, &'a str), (&'a TypedFileRecord, HashMap<&'a str, &'a str>)>;

fn structs(files: &[TypedFileRecord]) -> Structs<'_> {
    let go = files.iter().filter(|f| f.language == Language::Go);
    go.flat_map(|file| {
        let structs = file.declared_types.constants.iter();
        structs.map(move |(name, fields)| {
            let fields = fields.iter().map(|(f, t)| (f.as_str(), t.as_str()));
            let key = (package_path(&file.file_path), name.as_str());
            (key, (file, fields.collect()))
        })
    })
    .collect()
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
        let service = self.stub(receiver?, call, file)?;
        let edge = format!("{RESOLVED}{service}/{method}");
        Some((MessageRole::Producer, edge))
    }

    /// The service of the client stub `receiver`.
    fn stub(&self, receiver: &str, call: &CallStatement, file: &TypedFileRecord) -> Option<String> {
        let scope = call.enclosing_function_name.clone();
        let scope = scope.map_or(Scope::Global, Scope::Function);
        let bindings = merged_source_bindings(&file.assignments, &scope);
        let value = bindings.get(receiver).map_or(receiver, String::as_str);
        let value = value.trim();
        if value.contains('(') {
            let (qualifier, name) = qualified(constructor(value)?);
            let service = name.strip_prefix("New")?.strip_suffix(CLIENT)?;
            return self.packages.service(qualifier, name, service, file);
        }
        let hash = call.enclosing_function_hash.as_ref()?;
        let mut callables = file.callables.iter();
        let callable = callables.find(|c| c.metadata.hash == *hash)?;
        let (datatype, file) = self.type_of(value, callable, file)?;
        let (qualifier, name) = qualified(datatype.trim_start_matches('*'));
        self.packages
            .service(qualifier, name, name.strip_suffix(CLIENT)?, file)
    }

    /// Declared type of the parameter `value`, or of the field `value` of the receiver or of
    /// a parameter, and the file that declares it.
    fn type_of<'s>(
        &'s self,
        value: &str,
        callable: &'s ParsedCallable,
        file: &'s TypedFileRecord,
    ) -> Option<(&'s str, &'s TypedFileRecord)> {
        let (root, field) = match value.split_once('.') {
            Some((root, field)) => (root, Some(field)),
            None => (value, None),
        };
        let parameters = &callable.metadata.parameters;
        let parameter = parameters.iter().find(|p| p.name == root);
        let datatype = match (&callable.metadata.namespace, parameter) {
            (_, Some(parameter)) => parameter.datatype.as_deref()?,
            (Namespace::Class(name), None) if method_receiver_name(callable) == Some(root) => name,
            _ => return None,
        };
        let Some(field) = field else {
            return Some((datatype, file));
        };
        let name = datatype.trim_start_matches('*');
        let package = package_path(&file.file_path);
        let (file, fields) = self.structs.get(&(package, name))?;
        Some((fields.get(field)?, file))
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
