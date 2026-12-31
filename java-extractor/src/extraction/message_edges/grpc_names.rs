//! Proto names of the services in Java gRPC edges. An edge holds the name of the generated
//! class, whose Java package leads to the `.proto` file.

use std::collections::HashSet;

use models::grpc_stubs::service_names::{service_of, simple_name};
use models::ir::{language::Language, project::TypedFileRecord};
use models::{CommunicationProtocol, MessageEdge, MessageRole};
use statix::grpc_services::{Definition, definitions, full_name};

use super::{grpc::MUTINY, grpc_interfaces::INTERFACE};
use crate::extraction::type_names::{enclosing, in_package, wildcard_candidates};

const GRPC: &str = "Grpc";
const JAVA_PACKAGE: &str = "java_package";

pub(crate) fn resolve(files: &mut [TypedFileRecord]) {
    let known = definitions(files);
    let names: Vec<Vec<Option<String>>> = files
        .iter()
        .map(|file| {
            let edges = file.raw_message_edges.iter();
            edges
                .map(|edge| destination(edge, file, files, &known))
                .collect()
        })
        .collect();
    for (file, names) in files.iter_mut().zip(names) {
        for (edge, name) in file.raw_message_edges.iter_mut().zip(names) {
            edge.destination = name.unwrap_or_default();
        }
        // Names that differed as written can be one service.
        let mut servers = HashSet::new();
        file.raw_message_edges.retain(|edge| {
            edge.protocol != CommunicationProtocol::Grpc
                || !edge.destination.is_empty()
                    && (edge.role != MessageRole::Consumer
                        || servers.insert(edge.destination.clone()))
        });
    }
}

/// `None` for an interface that is not generated for a service.
fn destination(
    edge: &MessageEdge,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
    known: &[Definition],
) -> Option<String> {
    if file.language != Language::Java || edge.protocol != CommunicationProtocol::Grpc {
        return Some(edge.destination.clone());
    }
    let written = service_of(&edge.destination);
    let method = &edge.destination[written.len()..];
    let interface = written.strip_prefix(INTERFACE);
    let class = interface.unwrap_or(written);
    let service = simple_name(class);
    let mut classes = generated_classes(class, interface.map_or(GRPC, |_| ""), file);
    if interface.is_some() && is_in_own_package(service, file, files) {
        // Hides those of wildcard imports.
        classes.truncate(1);
    }
    let of_class = known.iter().copied().filter(|(_, definition)| {
        let proto_package = definition.full_name.rsplit_once('.').map_or("", |(p, _)| p);
        let options = &definition.language_packages;
        let package = options
            .get(JAVA_PACKAGE)
            .map_or(proto_package, String::as_str);
        classes.contains(&in_package(package, service))
    });
    let proto_name = |service| full_name(service, &file.file_path, of_class.clone());
    let name = match (proto_name(service), service.strip_prefix(MUTINY)) {
        (Some(name), _) => name,
        _ if interface.is_some() => {
            // Of two with one Java name, the simple name is left.
            let mut defined = of_class.map(|(_, d)| simple_name(&d.full_name));
            return defined
                .any(|name| name == service)
                .then(|| format!("{service}{method}"));
        }
        (None, Some(service)) if !service.is_empty() => proto_name(service).unwrap_or(service),
        _ => service,
    };
    Some(format!("{name}{method}"))
}

/// Does the project declare the type `name` in the package of `file`?
fn is_in_own_package(name: &str, file: &TypedFileRecord, files: &[TypedFileRecord]) -> bool {
    let package = &file.declared_types.package;
    files.iter().any(|f| {
        f.language == Language::Java
            && f.declared_types.package == *package
            && f.declared_types.constants.contains_key(name)
    })
}

/// The qualified names, without `suffix`, that the class of the service `written` can have.
fn generated_classes(written: &str, suffix: &str, file: &TypedFileRecord) -> Vec<String> {
    if written.contains('.') {
        return vec![written.to_string()];
    }
    let class = format!("{written}{suffix}");
    // The import may name a class inside the generated one.
    let imported = file.imports.iter().filter(|i| i.orig_name != "*");
    let imported = imported
        .flat_map(|i| enclosing(&i.orig_module))
        .find(|path| simple_name(path) == class);
    let classes = match imported {
        Some(path) => vec![path.to_string()],
        None => std::iter::once(in_package(&file.declared_types.package, &class))
            .chain(wildcard_candidates(&class, &file.imports))
            .collect(),
    };
    let service = |class: String| class.strip_suffix(suffix).map(str::to_string);
    classes.into_iter().filter_map(service).collect()
}
