use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use models::{
    CallStatement, MessageRole, ParsedCallable,
    assignments::{Assignment, AssignmentKey},
    ir::project::TypedFileRecord,
};

mod definitions;
mod grpc_provenance;
mod resolution;
mod values;
mod wrapped_literals;

use super::{shared::package_path, source_form::source_call};

/// Replaces Go message edges with concrete variants derived from project call
/// sites, then drops gRPC producers whose service the project never proves.
pub(super) fn resolve_message_edges(files: &mut [TypedFileRecord]) {
    let read = |path: &Path| std::fs::read_to_string(path).ok();
    let originals = wrapped_literals::unwrap(files, read);
    definitions::bind(files, read);
    resolve_variants(files);
    definitions::bind(files, read);
    wrapped_literals::restore(files, originals);
    grpc_provenance::drop_unproven_producers(files);
}

fn resolve_variants(files: &mut [TypedFileRecord]) {
    let snapshots = files
        .iter()
        .filter(|file| file.language == models::ir::language::Language::Go)
        .map(FileSnapshot::from)
        .collect::<Vec<_>>();
    for file in files
        .iter_mut()
        .filter(|file| file.language == models::ir::language::Language::Go)
    {
        file.raw_message_edges = file
            .raw_message_edges
            .iter()
            .flat_map(|edge| {
                let Some(source) = snapshot_for(&snapshots, &file.file_path) else {
                    return vec![edge.item.clone()];
                };
                let Some(callable) = source
                    .callables
                    .iter()
                    .find(|callable| callable.metadata.hash == edge.function_hash)
                else {
                    return vec![edge.item.clone()];
                };
                let known_values = values::known_values_for_source(&snapshots, &source.file_path);
                let declared = resolution::resolve_declared_edge(
                    edge,
                    callable,
                    source,
                    &snapshots,
                    &known_values,
                );
                if (edge.role != MessageRole::Producer && callable.metadata.name.starts_with("New"))
                    || has_ambiguous_method_name(callable, &snapshots)
                {
                    return declared;
                }
                let mut resolved = Vec::new();
                for invocation in matching_calls(callable, source, &snapshots) {
                    for edge in &declared {
                        resolved.extend(resolution::resolve_invocation(
                            edge,
                            callable,
                            invocation,
                            &snapshots,
                            &known_values,
                            0,
                            &mut HashSet::new(),
                        ));
                    }
                }
                if resolved.is_empty() {
                    declared
                } else {
                    resolved
                }
            })
            .map(Into::into)
            .collect();
    }
}

/// Returns true when multiple method implementations share a name across the project.
fn has_ambiguous_method_name(callable: &ParsedCallable, files: &[FileSnapshot]) -> bool {
    matches!(callable.metadata.namespace, models::Namespace::Class(_))
        && files
            .iter()
            .flat_map(|file| &file.callables)
            .filter(|candidate| candidate.metadata.name == callable.metadata.name)
            .count()
            > 1
}

pub(super) struct FileSnapshot {
    pub(super) file_path: String,
    pub(super) import_modules: Vec<String>,
    pub(super) callables: Vec<ParsedCallable>,
    /// Arguments are in source form.
    pub(super) calls: Vec<CallStatement>,
    pub(super) assignments: HashMap<AssignmentKey, Assignment>,
}

#[derive(Clone, Copy)]
pub(super) struct Invocation<'a> {
    pub(super) call: &'a CallStatement,
    pub(super) file: &'a FileSnapshot,
}

impl From<&TypedFileRecord> for FileSnapshot {
    /// Retains the call, callable, and assignment metadata needed for project resolution.
    fn from(file: &TypedFileRecord) -> Self {
        Self {
            file_path: file.file_path.clone(),
            import_modules: file
                .imports
                .iter()
                .map(|import| import.orig_module.clone())
                .collect(),
            callables: file.callables.clone(),
            calls: file.call_statements.iter().map(source_call).collect(),
            assignments: file.assignments.clone(),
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

/// Finds calls to a callable from its own package or an importing Go package.
pub(super) fn matching_calls<'a>(
    callable: &'a ParsedCallable,
    target_file: &FileSnapshot,
    files: &'a [FileSnapshot],
) -> Vec<Invocation<'a>> {
    let calls = files
        .iter()
        .filter(|file| package_matches(file, target_file))
        .flat_map(|file| file.calls.iter().map(move |call| Invocation { call, file }))
        .filter(|invocation| {
            invocation.call.function_name.rsplit('.').next()
                == Some(callable.metadata.name.as_str())
                && invocation.call.arguments.len() == callable.metadata.parameters.len()
        })
        .collect::<Vec<_>>();
    if !calls.is_empty() || !matches!(callable.metadata.namespace, models::Namespace::Class(_)) {
        return calls;
    }
    let matching_definitions = files
        .iter()
        .flat_map(|file| &file.callables)
        .filter(|candidate| candidate.metadata.name == callable.metadata.name)
        .count();
    if matching_definitions != 1 {
        return Vec::new();
    }

    files
        .iter()
        .flat_map(|file| file.calls.iter().map(move |call| Invocation { call, file }))
        .filter(|invocation| {
            invocation.call.function_name.rsplit('.').next()
                == Some(callable.metadata.name.as_str())
                && invocation.call.arguments.len() == callable.metadata.parameters.len()
        })
        .collect()
}

/// Checks whether a caller belongs to or imports the callable's package.
fn package_matches(caller: &FileSnapshot, target_file: &FileSnapshot) -> bool {
    let package = package_path(&target_file.file_path);
    if package_path(&caller.file_path) == package {
        return true;
    }
    let suffix = package
        .rsplit('/')
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("/");
    caller
        .import_modules
        .iter()
        .any(|module| module.replace('\\', "/").ends_with(&suffix))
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
}
