//! The interface `Orders` that Quarkus generates for a service, beside the stubs: injected as a
//! client, `@GrpcClient("orders") Orders orders`, and implemented by a server.

use std::collections::HashSet;

use models::grpc_stubs::service_names::simple_name;
use models::ir::{language::Language, project::TypedFileRecord};
use models::{MessageEdge, MessageRole, grpc_stubs};
use statix::util::named_operands;
use tree_sitter::{Node, Tree};

use crate::extraction::{
    endpoints::{annotations::is_named, spring_data_rest::module_root},
    fields::{descendants, field_text, has_annotation},
    type_names::{explicit_import, in_package, wildcard_candidates},
};

const CLIENT: &str = "@GrpcClient";
const SERVER: &str = "@GrpcService";
/// Stands before a service that only the name of an interface tells, until its `.proto` file is
/// found.
pub(super) const INTERFACE: &str = "interface ";

/// The nodes of `kinds` with `annotation`.
fn annotated<'t>(tree: &'t Tree, code: &str, kinds: &[&str], annotation: &str) -> Vec<Node<'t>> {
    if !code.contains(&annotation[1..]) {
        return vec![];
    }
    let mut nodes = descendants(tree.root_node());
    nodes.retain(|node| {
        kinds.contains(&node.kind()) && has_annotation(*node, code, |a| is_named(a, annotation))
    });
    nodes
}

/// The types, as written, of the fields and parameters that get a client.
pub(super) fn injected(tree: &Tree, code: &str) -> HashSet<String> {
    let clients = annotated(
        tree,
        code,
        &["field_declaration", "formal_parameter"],
        CLIENT,
    );
    let types = clients.into_iter().map(|c| field_text(c, "type", code));
    types.map(str::to_string).collect()
}

/// One consumer for each interface that a server implements.
pub(super) fn servers(tree: &Tree, code: &str, file_path: &str) -> Vec<MessageEdge> {
    let mut edges = Vec::new();
    for class in annotated(tree, code, &["class_declaration"], SERVER) {
        let Some(clause) = class.child_by_field_name("interfaces") else {
            continue;
        };
        // Below the `type_list`.
        for interface in named_operands(clause).into_iter().flat_map(named_operands) {
            edges.push(grpc_stubs::edge(
                MessageRole::Consumer,
                format!("{INTERFACE}{}", &code[interface.byte_range()]),
                field_text(class, "name", code).to_string(),
                String::new(),
                vec![],
                file_path,
            ));
        }
    }
    edges
}

/// The qualified names that the type written `name` in `file` can have, as Java looks it up.
pub(super) fn types(name: &str, file: &TypedFileRecord, files: &[TypedFileRecord]) -> Vec<String> {
    let package = &file.declared_types.package;
    let own = in_package(package, name);
    let mut in_file = file.declared_types.constants.keys();
    if in_file.any(|path| simple_name(path) == name) {
        return vec![own];
    }
    if let Some(imported) = explicit_import(name, &file.imports) {
        return vec![imported];
    }
    let module = module_root(&file.file_path);
    let is_own = files.iter().any(|f| {
        f.declared_types.constants.contains_key(name)
            && f.declared_types.package == *package
            && f.language == Language::Java
            && !f.language.is_test_path(&f.file_path)
            && module_root(&f.file_path) == module
    });
    // A type of the package hides those of wildcard imports.
    let imported = wildcard_candidates(name, &file.imports);
    let imported = imported.into_iter().filter(|_| !is_own);
    std::iter::once(own).chain(imported).collect()
}
