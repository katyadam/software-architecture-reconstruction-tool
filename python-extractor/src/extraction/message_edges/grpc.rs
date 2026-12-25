//! Python adapter for `models::grpc_stubs`: generated `<S>Stub(channel)`
//! clients and `add_<S>Servicer_to_server` registrations.

use models::grpc_stubs::{self, GrpcStubRules, strip_call};
use models::ir::{language::Language, project::TypedFileRecord};
use models::{CommunicationProtocol, Import, MessageEdge};

use super::grpc_modules::GrpcModules;

pub(super) const GENERATED_MODULE_MARKER: &str = "_pb2_grpc";
const STUB_SUFFIX: &str = "Stub";
const SERVER_PREFIX: &str = "add_";
const SERVER_SUFFIX: &str = "Servicer_to_server";
/// Multi-callable methods that invoke the RPC named by their receiver.
const RPC_WRAPPERS: &[&str] = &["future", "with_call"];

struct PythonGrpcRules<'a> {
    /// The file imports a generated `*_pb2_grpc` module.
    generated: bool,
    /// Name of the service in the code before its last name: `orders_pb2_grpc`, or none.
    full_name: &'a dyn Fn(Option<&str>, &str) -> Option<String>,
}

impl PythonGrpcRules<'_> {
    /// `service` of the generated name `<module>.<..>` or `<..>` that `callee` is.
    fn named(&self, callee: &str, service: &str) -> String {
        let module = callee.rsplit_once('.').map(|(module, _)| module);
        (self.full_name)(module, service).unwrap_or_else(|| service.to_string())
    }
}

impl GrpcStubRules for PythonGrpcRules<'_> {
    fn constructor_service(&self, expr: &str) -> Option<String> {
        let callee = strip_call(expr);
        if !self.generated || callee == expr.trim() {
            return None;
        }
        let name = callee.rsplit('.').next()?.strip_suffix(STUB_SUFFIX)?;
        name.starts_with(|c: char| c.is_ascii_uppercase())
            .then(|| self.named(callee, name))
    }

    fn server_call_service(&self, callee: &str) -> Option<String> {
        let name = callee.rsplit('.').next()?;
        let service = name
            .strip_prefix(SERVER_PREFIX)?
            .strip_suffix(SERVER_SUFFIX)?;
        (!service.is_empty()).then(|| self.named(callee, service))
    }

    fn is_rpc_wrapper(&self, method: &str) -> bool {
        RPC_WRAPPERS.contains(&method)
    }
}

/// Names of the client and of the registration that are generated for `service`.
pub(super) fn generated_names(service: &str) -> [String; 2] {
    [
        format!("{service}{STUB_SUFFIX}"),
        format!("{SERVER_PREFIX}{service}{SERVER_SUFFIX}"),
    ]
}

/// gRPC producers and consumers of one file.
pub fn identify_message_edges(file: &TypedFileRecord) -> Vec<MessageEdge> {
    named_edges(file, &|_, _| None)
}

/// Gives the gRPC edges the proto names of their services.
pub fn resolve(files: &mut [TypedFileRecord]) {
    let known = GrpcModules::new(files);
    let edges: Vec<Vec<MessageEdge>> = files
        .iter()
        .map(|file| match file.language == Language::Python {
            true => named_edges(file, &|module, service| {
                known.full_name(module, service, file)
            }),
            false => vec![],
        })
        .collect();
    for (file, edges) in files.iter_mut().zip(edges) {
        if file.language == Language::Python {
            file.raw_message_edges
                .retain(|edge| edge.protocol != CommunicationProtocol::Grpc);
            file.raw_message_edges
                .extend(edges.into_iter().map(Into::into));
        }
    }
}

fn named_edges(
    file: &TypedFileRecord,
    full_name: &dyn Fn(Option<&str>, &str) -> Option<String>,
) -> Vec<MessageEdge> {
    let rules = PythonGrpcRules {
        generated: file.imports.iter().any(imports_generated),
        full_name,
    };
    let calls: Vec<_> = file
        .call_statements
        .iter()
        .map(|c| c.metadata.clone())
        .collect();
    grpc_stubs::edges(&rules, &calls, &file.assignments, &file.file_path)
}

fn imports_generated(import: &Import) -> bool {
    [&import.orig_module, &import.orig_name]
        .iter()
        .any(|part| part.contains(GENERATED_MODULE_MARKER))
}
