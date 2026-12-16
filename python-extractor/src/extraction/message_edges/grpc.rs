//! Python adapter for `models::grpc_stubs`: generated `<S>Stub(channel)`
//! clients and `add_<S>Servicer_to_server` registrations.

use models::grpc_stubs::{self, GrpcStubRules, strip_call};
use models::ir::project::TypedFileRecord;
use models::{Import, MessageEdge};

const GENERATED_MODULE_MARKER: &str = "_pb2_grpc";
const STUB_SUFFIX: &str = "Stub";
const SERVER_PREFIX: &str = "add_";
const SERVER_SUFFIX: &str = "Servicer_to_server";
/// Multi-callable methods that invoke the RPC named by their receiver.
const RPC_WRAPPERS: &[&str] = &["future", "with_call"];

struct PythonGrpcRules {
    /// The file imports a generated `*_pb2_grpc` module.
    generated: bool,
}

impl GrpcStubRules for PythonGrpcRules {
    fn constructor_service(&self, expr: &str) -> Option<String> {
        let callee = strip_call(expr);
        if !self.generated || callee == expr.trim() {
            return None;
        }
        let name = callee.rsplit('.').next()?.strip_suffix(STUB_SUFFIX)?;
        name.starts_with(|c: char| c.is_ascii_uppercase())
            .then(|| name.to_string())
    }

    fn server_call_service(&self, callee: &str) -> Option<String> {
        let name = callee.rsplit('.').next()?;
        let service = name
            .strip_prefix(SERVER_PREFIX)?
            .strip_suffix(SERVER_SUFFIX)?;
        (!service.is_empty()).then(|| service.to_string())
    }

    fn is_rpc_wrapper(&self, method: &str) -> bool {
        RPC_WRAPPERS.contains(&method)
    }
}

/// gRPC producers and consumers of one file.
pub fn identify_message_edges(file: &TypedFileRecord) -> Vec<MessageEdge> {
    let rules = PythonGrpcRules {
        generated: file.imports.iter().any(imports_generated),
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
