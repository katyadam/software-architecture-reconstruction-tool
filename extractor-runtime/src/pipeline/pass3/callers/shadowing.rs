//! What else a name can stand for where a call is.

use models::{
    CallStatement, Callable, Namespace, ParsedCallable,
    ir::{ast::Stmt, project::TypedFileRecord},
};
use statix::bindings::{count_bindings, count_values};

use crate::{
    language_rules::rules, pipeline::pass3::environment::pass_module::MODULE_CALLABLE_NAME,
};

/// Whether the functions around `call` bind the imported `name` to something else. `None` stands
/// for an import that failed.
pub(super) fn is_rebound_around(name: &str, call: &CallStatement, file: &TypedFileRecord) -> bool {
    let root = name.split('.').next().unwrap_or(name);
    let hash = call.enclosing_function_hash.as_deref().unwrap_or_default();
    bindings_in(root, hash, file, count_values) > 0
}

/// Whether the functions around `call`, or `file` anywhere else, bind the imported `name` to
/// something else.
pub(super) fn is_rebound(name: &str, call: &CallStatement, file: &TypedFileRecord) -> bool {
    let root = name.split('.').next().unwrap_or(name);
    let mut callables = file.callables.iter();
    let module = callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME);
    is_rebound_around(name, call, file)
        || file.declared_types.classes.contains_key(root)
        || has_function(root, file)
        || module.is_some_and(|module| count_values(&module.ast.statements, root) > 0)
}

/// Whether no function around `call` binds the name `called` to something else than `callee`.
pub(super) fn is_unshadowed(
    called: &str,
    callee: &Callable,
    call: &CallStatement,
    file: &TypedFileRecord,
) -> bool {
    let definers = file.callables.iter().filter(|c| defines(c, &callee.hash));
    let definers: Vec<_> = definers.map(|c| &c.metadata.hash).collect();
    // The definition of a nested function is a binding itself.
    let around = call.enclosing_function_hash.as_ref();
    let in_reach = definers.is_empty() || around.is_some_and(|hash| definers.contains(&hash));
    in_reach && bindings_at(called, call, file) == usize::from(!definers.is_empty())
}

pub(super) fn is_nested(function: &Callable, file: &TypedFileRecord) -> bool {
    let mut callables = file.callables.iter();
    callables.any(|c| defines(c, &function.hash))
}

/// Whether `file` itself defines the function `name`, not in another one or in a class.
pub(super) fn has_function(name: &str, file: &TypedFileRecord) -> bool {
    let mut callables = file.callables.iter().map(|c| &c.metadata);
    callables.any(|c| {
        matches!(c.namespace, Namespace::Module(_))
            && rules(file.language).simple_name(&c.name) == name
            && !is_nested(c, file)
    })
}

fn defines(function: &ParsedCallable, nested_hash: &str) -> bool {
    function.ast.nested.iter().any(|n| n.hash == nested_hash)
}

/// How often the function around `call`, and the functions around that, bind `name`.
pub(in crate::pipeline::pass3) fn bindings_at(
    name: &str,
    call: &CallStatement,
    file: &TypedFileRecord,
) -> usize {
    let hash = call.enclosing_function_hash.as_deref().unwrap_or_default();
    bindings_in(name, hash, file, count_bindings)
}

/// `count`: how often statements bind a name.
fn bindings_in(
    name: &str,
    function_hash: &str,
    file: &TypedFileRecord,
    count: fn(&[Stmt], &str) -> usize,
) -> usize {
    let has_name = |c: &&ParsedCallable| rules(file.language).simple_name(&c.metadata.name) == name;
    let mut functions = file.callables.iter();
    let Some(function) = functions.find(|c| c.metadata.hash == function_hash) else {
        return 0;
    };
    let parameters = function.metadata.parameters.iter();
    let nested = file.callables.iter().filter(has_name);
    let nested = nested.filter(|c| defines(function, &c.metadata.hash));
    let around = file.callables.iter().filter(|c| defines(c, function_hash));
    // `*args` has its star.
    parameters
        .filter(|p| p.name.trim_start_matches('*') == name)
        .count()
        + count(&function.ast.statements, name)
        + nested.count()
        + around
            .map(|c| bindings_in(name, &c.metadata.hash, file, count))
            .sum::<usize>()
}
