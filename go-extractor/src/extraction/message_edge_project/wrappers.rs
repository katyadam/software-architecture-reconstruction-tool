//! The functions whose callers can tell what a message is.

use std::collections::HashSet;

use models::ir::project::TypedFileRecord;

use super::{callers::enclosing, grpc_stubs::RESOLVED, resolution::MAX_RESOLUTION_DEPTH};

/// Names of the functions that send or read a message, and of those that call them.
pub(super) fn wrappers<'a>(files: &[&'a TypedFileRecord]) -> HashSet<&'a str> {
    let mut found = HashSet::new();
    for file in files {
        let edges = file.raw_message_edges.iter();
        // A gRPC service that is known needs no caller.
        let edges = edges.filter(|edge| !edge.destination.starts_with(RESOLVED));
        let hashes: HashSet<_> = edges.map(|edge| &edge.function_hash).collect();
        let functions = file.callables.iter().map(|callable| &callable.metadata);
        let functions = functions.filter(|function| hashes.contains(&function.hash));
        found.extend(functions.map(|function| function.name.as_str()));
    }
    for _ in 0..MAX_RESOLUTION_DEPTH {
        let calls = files.iter().flat_map(|file| {
            let calls = file.call_statements.iter();
            let calls = calls.filter(|call| found.contains(called(&call.metadata.function_name)));
            calls.filter_map(|call| Some(enclosing(call, file)?.metadata.name.as_str()))
        });
        let callers: Vec<_> = calls.collect();
        found.extend(callers);
    }
    found
}

/// `Publish` of `s.broker.Publish`.
pub(super) fn called(function: &str) -> &str {
    function.rsplit('.').next().unwrap_or(function)
}
