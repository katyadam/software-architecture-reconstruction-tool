//! `r.Mount("/shop", shop.Routes())`: the router that a function of the project returns is
//! served under the prefix.

use std::ops::Deref;

use models::ir::ast::{Expr, Stmt};
use models::ir::{language::Language, project::TypedFileRecord};
use models::{ParsedCallStatement, RouteFact, Scope};

use super::{call_scope, is_test, prefix_text, span};
use crate::extraction::{
    endpoint_frameworks::{closure_routers, receiver_and_method, receiver_router},
    message_edge_project::callers::Callers,
};

/// The facts for the files with the `Mount` calls.
pub(super) fn facts<'a>(
    files: &'a [TypedFileRecord],
    callers: &impl Deref<Target = Callers<'a>>,
) -> Vec<(usize, RouteFact)> {
    let go = files.iter().filter(|f| f.language == Language::Go);
    let mut mounts = Vec::new();
    for (at, file) in files.iter().enumerate().filter(|(_, f)| !is_test(f)) {
        let calls = file.call_statements.iter();
        mounts.extend(calls.filter_map(|mount| Some((at, mount, mounted_call(mount, file)?))));
    }
    let facts = mounts.into_iter().filter_map(|(at, mount, mounted)| {
        let name = mounted.metadata.function_name.rsplit('.').next()?;
        let mut called = go.clone().filter_map(|child| {
            let mut named = child.callables.iter().filter(|c| c.metadata.name == name);
            // The resolver cannot tell two methods of one name in a file apart.
            let function = named.next().filter(|_| named.next().is_none())?;
            let mut calls = callers.of(function, child, true).into_iter();
            calls.find(|(_, call, _)| std::ptr::eq(*call, mounted))?;
            Some((child, function))
        });
        let (child, function) = called.next().filter(|_| called.next().is_none())?;
        let returned = function.ast.statements.iter().find_map(|s| match s {
            Stmt::Return(Expr::Var(name)) => Some(name.clone()),
            _ => None,
        });
        let (file, scope) = (&files[at], call_scope(&mount.metadata));
        let closures = closure_routers(&file.call_statements, &file.imports);
        let parent = receiver_and_method(mount)?.0;
        let fact = RouteFact::AttachIn {
            parent: receiver_router(&closures, &file.call_statements, mount, parent),
            prefix: prefix_text(file, &scope, mount.raw_arguments[0].trim())?,
            scope,
            file_path: child.file_path.clone(),
            child_scope: Scope::Function(function.metadata.signature.clone()),
            child: returned?,
            call: Some(span(mounted)),
        };
        Some((at, fact))
    });
    facts.collect()
}

/// `shop.Routes()` of `r.Mount("/shop", shop.Routes())`.
fn mounted_call<'a>(
    mount: &ParsedCallStatement,
    file: &'a TypedFileRecord,
) -> Option<&'a ParsedCallStatement> {
    receiver_and_method(mount).filter(|(_, method)| *method == "Mount")?;
    let child = mount.raw_arguments.get(1)?.trim();
    let span = mount.call_span.start_byte..mount.call_span.end_byte;
    let calls = file.call_statements.iter().filter(|call| {
        let rest = child.strip_prefix(&call.metadata.function_name);
        span.contains(&call.call_span.start_byte) && rest.is_some_and(|r| r.starts_with('('))
    });
    // `newShop(db).Routes()` also starts with the call of `newShop`.
    calls.max_by_key(|call| call.metadata.function_name.len())
}
