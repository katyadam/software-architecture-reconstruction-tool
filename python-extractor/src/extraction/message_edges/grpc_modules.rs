//! The proto definitions behind generated `*_pb2_grpc` modules: `shop/orders_pb2_grpc.py`
//! itself, or the `orders.proto` it is made from.

use std::path::Path;

use models::Import;
use models::grpc_stubs::service_names::simple_name;
use models::ir::{language::Language, project::TypedFileRecord, syntax::GrpcService};
use statix::grpc_services::{definitions, full_name};

use super::grpc::{GENERATED_MODULE_MARKER, generated_names};

/// Called with the full service name in generated code.
const HANDLER_FACTORY: &str = "method_handlers_generic_handler";

pub(super) struct GrpcModules {
    /// Path of the defining file, its path without `_pb2_grpc.py` or `.proto`, the service.
    known: Vec<(String, String, GrpcService)>,
}

impl GrpcModules {
    pub(super) fn new(files: &[TypedFileRecord]) -> Self {
        let python = files.iter().filter(|f| f.language == Language::Python);
        let generated = python.flat_map(|file| {
            let calls = file.call_statements.iter().map(|c| &c.metadata);
            let calls = calls.filter(|c| c.function_name.ends_with(HANDLER_FACTORY));
            let names = calls.filter_map(|c| c.arguments.first());
            names.map(|name| {
                let service = GrpcService {
                    full_name: name.value.trim_matches(['"', '\'']).to_string(),
                    language_packages: Default::default(),
                };
                (file.file_path.clone(), service)
            })
        });
        let protos = definitions(files).into_iter();
        let protos = protos.map(|(path, service)| (path.to_string(), service.clone()));
        let known = generated.chain(protos).map(|(path, service)| {
            let stem = Path::new(&path).with_extension("");
            let stem = stem.to_string_lossy();
            // protoc names the module of `pay-service.proto` with underscores.
            let stem = stem
                .trim_end_matches(GENERATED_MODULE_MARKER)
                .replace('-', "_");
            (path.clone(), format!("/{stem}"), service)
        });
        Self {
            known: known.collect(),
        }
    }

    /// Full name of `service` in the module that `file` calls `module`; without one, the
    /// service is imported by name.
    pub(super) fn full_name(
        &self,
        module: Option<&str>,
        service: &str,
        file: &TypedFileRecord,
    ) -> Option<String> {
        let names = generated_names(service);
        let modules = file.imports.iter().filter(|i| match module {
            Some(module) => i.codeword == module,
            None => names.contains(&i.orig_name),
        });
        let path = modules.filter_map(module_path).next()?.replace('-', "_");
        let defines = |end: &str| {
            let of_module = self.known.iter().filter(|(_, stem, _)| stem.ends_with(end));
            let services = of_module.map(|(path, _, service)| (path.as_str(), service));
            services
                .filter(|(_, s)| simple_name(&s.full_name) == service)
                .collect::<Vec<_>>()
        };
        let mut candidates = defines(&path);
        if candidates.is_empty() {
            // A `.proto` need not lie where its module does.
            candidates = defines(&path[path.rfind('/')?..]);
        }
        full_name(service, &file.file_path, candidates.into_iter()).map(str::to_string)
    }
}

/// `/shop/orders` for an import of the module `shop.orders_pb2_grpc`.
fn module_path(import: &Import) -> Option<String> {
    let parts = import
        .orig_module
        .split('.')
        .chain([import.orig_name.as_str()]);
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    let at = parts
        .iter()
        .position(|p| p.ends_with(GENERATED_MODULE_MARKER))?;
    let path = parts[..=at].join("/");
    Some(format!(
        "/{}",
        path.trim_end_matches(GENERATED_MODULE_MARKER)
    ))
}
