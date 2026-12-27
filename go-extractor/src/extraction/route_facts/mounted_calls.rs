//! `r.Mount("/shop", shop.Routes())`: the router that a function of the project returns is
//! served under the prefix.

use models::ir::ast::{Expr, Stmt};
use models::ir::{language::Language, language_rules::ProjectFiles, project::TypedFileRecord};
use models::{ParsedCallStatement, RouteFact, Scope};

use super::{call_scope, prefix_text};
use crate::extraction::{
    endpoint_frameworks::{closure_routers, scoped_router},
    message_edge_project::callers::Callers,
};

/// Adds the facts to the files with the `Mount` calls.
pub(in crate::extraction) fn resolve(files: &mut [TypedFileRecord]) {
    let go = files.iter().filter(|f| f.language == Language::Go);
    let mut mounts = Vec::new();
    for (at, file) in files.iter().enumerate() {
        let calls = file.call_statements.iter();
        mounts.extend(calls.filter_map(|mount| Some((at, mount, mounted_call(mount, file)?))));
    }
    if mounts.is_empty() {
        return;
    }
    let project = ProjectFiles::new(go.clone().map(|f| f.file_path.as_str()));
    let callers = Callers::new(files, &project, |path| std::fs::read_to_string(path).ok());
    let facts = mounts.into_iter().filter_map(|(at, mount, mounted)| {
        let name = mounted.metadata.function_name.rsplit('.').next()?;
        let mut called = go.clone().filter_map(|child| {
            let mut named = child.callables.iter().filter(|c| c.metadata.name == name);
            // The resolver cannot tell two methods of one name in a file apart.
            let function = named.next().filter(|_| named.next().is_none())?;
            let calls = callers.of(function, child, true);
            let is_called = calls
                .iter()
                .any(|(_, call, _)| std::ptr::eq(*call, mounted));
            is_called.then_some((child, function))
        });
        let (child, function) = called.next().filter(|_| called.next().is_none())?;
        let returned = function.ast.statements.iter().find_map(|s| match s {
            Stmt::Return(Expr::Var(name)) => Some(name.clone()),
            _ => None,
        });
        let (file, scope) = (&files[at], call_scope(&mount.metadata));
        let closures = closure_routers(&file.call_statements, &file.imports);
        let parent = mount.metadata.function_name.strip_suffix(".Mount")?.trim();
        let fact = RouteFact::AttachIn {
            parent: scoped_router(&closures, mount.call_span.start_byte, parent),
            prefix: prefix_text(file, &scope, mount.raw_arguments[0].trim())?,
            scope,
            file_path: child.file_path.clone(),
            child_scope: Scope::Function(function.metadata.signature.clone()),
            child: returned?,
        };
        Some((at, fact))
    });
    for (at, fact) in facts.collect::<Vec<_>>() {
        files[at].route_facts.push(fact);
    }
}

/// `shop.Routes()` of `r.Mount("/shop", shop.Routes())`.
fn mounted_call<'a>(
    mount: &ParsedCallStatement,
    file: &'a TypedFileRecord,
) -> Option<&'a ParsedCallStatement> {
    let [_, child] = mount.raw_arguments.as_slice() else {
        return None;
    };
    let is_mount = mount.metadata.function_name.ends_with(".Mount");
    let span = mount.call_span.start_byte..mount.call_span.end_byte;
    let calls = file.call_statements.iter().filter(|call| {
        let rest = child.trim().strip_prefix(&call.metadata.function_name);
        is_mount
            && span.contains(&call.call_span.start_byte)
            && rest.is_some_and(|rest| rest.starts_with('('))
    });
    // `newShop(db).Routes()` also starts with the call of `newShop`.
    calls.max_by_key(|call| call.metadata.function_name.len())
}
