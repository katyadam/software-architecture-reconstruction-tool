//! The routers that a function of the project gets: `users.Routes(r)`, and `r.Route("/p", users)`,
//! where the framework calls the function.

use models::ir::project::TypedFileRecord;
use models::{Namespace, ParsedCallStatement, ParsedCallable, RouteFact, Scope};

use super::{call_scope, is_test, mounted_calls::mounted_call, prefix_text, span};
use crate::extraction::{
    endpoint_frameworks::{
        ClosureRouter, ROUTER_CONSTRUCTORS, ROUTER_PARAMETER_TYPES, SERVE_MUX_PARAMETER_TYPES,
        closure_routers, is_router_type, receiver_and_method, receiver_router, scoped_router,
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
                let is_helper = parameter.datatype.as_ref().is_some_and(is_router);
                if is_helper && is_only(&function.metadata.name) {
                    helpers.push((file, function, index));
                }
            }
        }
    }
    helpers
}

/// The facts for the files that pass the routers.
pub(super) fn facts(files: &[TypedFileRecord], callers: &Callers) -> Vec<(usize, RouteFact)> {
    let mut facts = Vec::new();
    let helpers = helpers(files);
    for (at, file) in files.iter().enumerate().filter(|(_, f)| !is_test(f)) {
        let closures = closure_routers(&file.call_statements, &file.imports);
        let calls = &file.call_statements;
        // The mount says what these serve.
        let mounted: Vec<_> = calls.iter().filter_map(|c| mounted_call(c, file)).collect();
        for call in calls.iter().filter(|call| !mounted.contains(call)) {
            let value = function_value(file, &closures, call);
            let value = value.iter().map(|(named, given)| (named, Some(given)));
            for (named, given) in value.chain([(call, None)]) {
                let run = helpers.iter().filter(|h| runs(named, file, h, callers));
                let run =
                    run.filter(|_| is_one_value(&named.metadata.function_name, file, &closures));
                facts.extend(run.map(|(child, function, index)| {
                    let own = || (argument(call, *index, &closures), NO_PREFIX.to_string());
                    let (parent, prefix) = given.cloned().unwrap_or_else(own);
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

/// The router that `call` passes. `r := chi.NewRouter()` in a closure hides its parameter.
fn argument(call: &ParsedCallStatement, index: usize, closures: &[ClosureRouter]) -> String {
    let router = call.raw_arguments.get(index).map_or("", |r| r.trim());
    let is_new = |value: &str| ROUTER_CONSTRUCTORS.iter().any(|new| value.starts_with(new));
    if own_values(closures, router).into_iter().any(is_new) {
        return router.to_string();
    }
    scoped_router(closures, call.call_span.start_byte, router)
}

/// Two closures may each have an `h` for `h.Routes(r)`, of two types.
fn is_one_value(name: &String, file: &TypedFileRecord, closures: &[ClosureRouter]) -> bool {
    let all = file.call_statements.iter();
    let uses = all.filter(|c| c.raw_arguments.contains(name) || c.metadata.function_name == *name);
    let root = name.split('.').next().unwrap_or(name);
    own_values(closures, root).is_empty() || uses.count() < 2
}

/// The values that closures give to a variable `name` of their own.
fn own_values<'a>(closures: &'a [ClosureRouter], name: &str) -> Vec<&'a str> {
    let assigned = format!("{name} := ");
    let texts = closures.iter().flat_map(|c| &c.call.raw_arguments);
    let values = texts.flat_map(|text| {
        let found = text.match_indices(&assigned);
        let whole = found.filter(|(at, _)| !text[..*at].ends_with(char::is_alphanumeric));
        whole.map(|(at, name)| &text[at + name.len()..])
    });
    values.collect()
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
    let known = prefix_text(file, &call_scope(&call.metadata), prefix.trim());
    let parent = receiver_router(closures, &file.call_statements, call, receiver);
    // Without a known prefix the routes keep their own path: the text is no router.
    let unknown = (prefix.to_string(), NO_PREFIX.to_string());
    let given = known.map_or(unknown, |known| (parent, known));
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
    // Another main package in the directory may have a function of the name.
    let is_own = |c: &ParsedCallable| {
        c.metadata.name == name && matches!(c.metadata.namespace, Namespace::Module(_))
    };
    if name.rsplit('.').next() != Some(&function.metadata.name)
        || !std::ptr::eq(file, *child) && file.callables.iter().any(is_own)
    {
        return false;
    }
    let calls = callers.among([(file, call)].into_iter(), function, child, true);
    calls.iter().any(|(_, _, f)| !is_local(name, file, f))
}
