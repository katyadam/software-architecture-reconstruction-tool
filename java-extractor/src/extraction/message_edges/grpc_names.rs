//! Proto names of the services in Java gRPC edges. An edge holds the name of the generated
//! class, whose Java package leads to the `.proto` file.

use std::collections::HashSet;

use models::grpc_stubs::service_names::{service_of, simple_name};
use models::ir::{language::Language, project::TypedFileRecord};
use models::{CommunicationProtocol, MessageEdge, MessageRole};
use statix::grpc_services::{Definition, definitions, full_name};

use super::{
    grpc::MUTINY,
    grpc_interfaces::{self, INTERFACE},
};
use crate::extraction::type_names::{enclosing, in_package, wildcard_candidates};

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
    let classes = match interface {
        Some(interface) => grpc_interfaces::types(interface, file, files),
        None => generated_classes(class, file),
    };
    let of_class = known.iter().copied().filter(|(_, definition)| {
        let proto_package = definition.full_name.rsplit_once('.').map_or("", |(p, _)| p);
        let options = &definition.language_packages;
        let package = options
            .get(JAVA_PACKAGE)
            .map_or(proto_package, String::as_str);
        classes.contains(&in_package(package, service))
    });
    let plain = service.strip_prefix(MUTINY).filter(|_| interface.is_none());
    let mut names = [Some(service), plain].into_iter().flatten();
    // Of two services with one Java name, the simple name is left.
    let name = names.find_map(|name| {
        let is_defined = |(_, d): Definition| simple_name(&d.full_name) == name;
        full_name(name, &file.file_path, of_class.clone())
            .or_else(|| of_class.clone().any(is_defined).then_some(name))
    });
    let name = name.or_else(|| interface.is_none().then_some(service))?;
    Some(format!("{name}{method}"))
}

/// The qualified names, without `Grpc`, that the class of the service `written` can have.
fn generated_classes(written: &str, file: &TypedFileRecord) -> Vec<String> {
    if written.contains('.') {
        return vec![written.to_string()];
    }
    let class = format!("{written}Grpc");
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
    let service = |class: String| class.strip_suffix("Grpc").map(str::to_string);
    classes.into_iter().filter_map(service).collect()
}
