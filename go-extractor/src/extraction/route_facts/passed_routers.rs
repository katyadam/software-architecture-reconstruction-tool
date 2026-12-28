//! The routers that a function of the project gets: `users.Routes(r)`, and `r.Route("/p", users)`,
//! where the framework calls the function.

use std::ops::Deref;

use models::ir::project::TypedFileRecord;
use models::{Namespace, ParsedCallStatement, ParsedCallable, RouteFact, Scope};

use super::{call_scope, is_test, prefix_text, span};
use crate::extraction::{
    endpoint_frameworks::{
        ClosureRouter, ROUTER_PARAMETER_TYPES, SERVE_MUX_PARAMETER_TYPES, closure_routers,
        is_router_type, receiver_and_method, receiver_router, scoped_router,
    },
    message_edge_project::callers::{Callers, is_local},
};

const NO_PREFIX: &str = "\"\"";

/// A function with a router parameter, and the position of the parameter.
type Helper<'a> = (&'a TypedFileRecord, &'a ParsedCallable, usize);

fn helpers(files: &[TypedFileRecord]) -> Vec<Helper<'_>> {
    let mut helpers = Vec::new();
    for file in files {
        let is_router = |kind: &String| {
            let mut types = [ROUTER_PARAMETER_TYPES, SERVE_MUX_PARAMETER_TYPES].into_iter();
            types.any(|types| is_router_type(kind, &file.imports, types))
        };
        // The resolver cannot tell two methods of one name in a file apart.
        let names = || file.callables.iter().map(|c| &c.metadata.name);
        let is_only = |name: &String| names().filter(|n| *n == name).count() == 1;
        for function in &file.callables {
            for (index, parameter) in function.metadata.parameters.iter().enumerate() {
                if parameter.datatype.as_ref().is_some_and(is_router)
                    && is_only(&function.metadata.name)
                {
                    helpers.push((file, function, index));
                }
            }
        }
    }
    helpers
}

/// The facts for the files that pass the routers.
pub(super) fn facts<'a>(
    files: &'a [TypedFileRecord],
    callers: &impl Deref<Target = Callers<'a>>,
) -> Vec<(usize, RouteFact)> {
    let mut facts = Vec::new();
    let helpers = helpers(files);
    for (at, file) in files.iter().enumerate().filter(|(_, f)| !is_test(f)) {
        let closures = closure_routers(&file.call_statements, &file.imports);
        for call in &file.call_statements {
            let value = function_value(file, &closures, call);
            let value = value.iter().map(|(named, given)| (named, Some(given)));
            for (named, given) in value.chain([(call, None)]) {
                let run = helpers.iter().filter(|h| runs(named, file, h, callers));
                facts.extend(run.map(|(child, function, index)| {
                    let (parent, prefix) = given.cloned().unwrap_or_else(|| {
                        let router = call.raw_arguments.get(*index).map_or("", |r| r.trim());
                        let parent = scoped_router(&closures, call.call_span.start_byte, router);
                        (parent, NO_PREFIX.to_string())
                    });
                    let fact = RouteFact::AttachIn {
                        scope: call_scope(&call.metadata),
                        parent,
                        prefix,
                        file_path: child.file_path.clone(),
                        child_scope: Scope::Function(function.metadata.signature.clone()),
                        child: function.metadata.parameters[*index].name.clone(),
                        call: given.is_none().then(|| span(call)),
                    };
                    (at, fact)
                }));
            }
        }
    }
    facts
}

/// `r.Route("/p", users)` or `r.Group(users)` as the call `users(r)`, with router and prefix.
fn function_value(
    file: &TypedFileRecord,
    closures: &[ClosureRouter],
    call: &ParsedCallStatement,
) -> Option<(ParsedCallStatement, (String, String))> {
    let (receiver, method) = receiver_and_method(call)?;
    let (prefix, name) = match (method, call.raw_arguments.as_slice()) {
        ("Route", [prefix, name, ..]) => (prefix.as_str(), name.trim()),
        ("Group", [name]) => (NO_PREFIX, name.trim()),
        _ => return None,
    };
    let in_name = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    let mut named = name.chars().all(in_name).then(|| call.clone())?;
    named.metadata.function_name = name.to_string();
    named.metadata.arguments.truncate(1);
    let given = match prefix_text(file, &call_scope(&call.metadata), prefix.trim()) {
        Some(known) => (
            receiver_router(closures, &file.call_statements, call, receiver),
            known,
        ),
        // The routes keep their own path: the text is no router.
        None => (prefix.to_string(), NO_PREFIX.to_string()),
    };
    Some((named, given))
}

/// Whether `call` of `file` runs the function of the helper.
fn runs(
    call: &ParsedCallStatement,
    file: &TypedFileRecord,
    (child, function, _): &Helper,
    callers: &Callers,
) -> bool {
    let name = call.metadata.function_name.as_str();
    if name.rsplit('.').next() != Some(&function.metadata.name) {
        return false;
    }
    // Another main package in the directory may have a function of the name.
    let is_own = |c: &ParsedCallable| {
        c.metadata.name == name && matches!(c.metadata.namespace, Namespace::Module(_))
    };
    let is_other = !std::ptr::eq(file, *child) && file.callables.iter().any(is_own);
    let calls = callers.among([(file, call)].into_iter(), function, child, true);
    !is_other
        && calls
            .iter()
            .any(|(_, _, within)| !is_local(name, file, within))
}
