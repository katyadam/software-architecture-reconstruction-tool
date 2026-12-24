//! Which calls run a function of the project.

use models::{
    AssignmentKey, CallStatement, Callable, Namespace, ParsedCallStatement, ParsedCallable, Scope,
    ir::{
        language::Language,
        project::{ImportKind, ProjectIR, TypedFileRecord},
    },
};

use statix::call_site::count_bindings;

use crate::{
    language_rules::rules,
    pipeline::pass3::definitions::{MAX_STEPS, declaration, declares},
};

/// The calls that run `callee`, each with its file. Those of tests say nothing about the
/// running system.
pub(super) fn calls_of<'p>(
    callee: &Callable,
    language: Language,
    project_ir: &'p ProjectIR,
) -> Vec<(&'p TypedFileRecord, &'p ParsedCallStatement)> {
    let is_test = |path: &str| language.is_test_path(path);
    let counts = |file: &TypedFileRecord| is_test(&callee.file_path) || !is_test(&file.file_path);
    if let Some(mut calls) = rules(language).calls_of(callee, &project_ir.files) {
        calls.retain(|(file, _)| counts(file));
        return calls;
    }
    let files = project_ir.files.iter();
    let files = files.filter(|file| file.language == language && counts(file));
    let calls = files.flat_map(|file| {
        let calls = file.call_statements.iter();
        calls
            .filter(|call| runs(&call.metadata, callee, file, project_ir))
            .map(move |call| (file, call))
    });
    calls.collect()
}

fn runs(
    call: &CallStatement,
    callee: &Callable,
    file: &TypedFileRecord,
    project_ir: &ProjectIR,
) -> bool {
    let name = rules(file.language).simple_name(&callee.name);
    let (receiver, called) = match call.function_name.rsplit_once('.') {
        Some((receiver, called)) => (Some(receiver), called),
        None => (None, call.function_name.as_str()),
    };
    let is = |symbol: &str, declared: &str, file: &TypedFileRecord| match file
        .imports
        .iter()
        .find(|i| i.codeword == symbol)
    {
        Some(import) => {
            import.orig_name == declared
                && imported_from(callee, symbol, file, project_ir).is_some()
        }
        None => file.file_path == callee.file_path && declared == symbol,
    };
    match (&callee.namespace, receiver) {
        (Namespace::Module(_), None) => {
            is(called, name, file) && is_unshadowed(called, callee, call, file)
        }
        (Namespace::Module(_), Some(module)) => {
            let kind = imported_from(callee, module, file, project_ir);
            called == name && matches!(kind, Some(ImportKind::Module))
        }
        (Namespace::Class(class), None) => callee.is_constructor && is(called, class, file),
        (Namespace::Class(class), Some(receiver)) if called == name => {
            let first = callee.parameters.first();
            let own = call.is_self_invoke
                && first.is_some_and(|p| p.name == receiver)
                && file.file_path == callee.file_path
                && call.enclosing_class_name.as_ref() == Some(class);
            let object = || class_of(receiver, call, file, project_ir);
            own || object().is_some_and(|(symbol, file)| is(symbol, class, file))
        }
        _ => false,
    }
}

/// What `symbol` in `file` is, if it is imported from the file of `callee`.
fn imported_from<'p>(
    callee: &Callable,
    symbol: &str,
    file: &TypedFileRecord,
    project_ir: &'p ProjectIR,
) -> Option<&'p ImportKind> {
    // Functions of a file can import the same name from different modules.
    let mut imports = file.imports.iter().filter(|i| i.codeword == symbol);
    let first = imports.next()?;
    if imports.any(|i| i.orig_module != first.orig_module) {
        return None;
    }
    let target = project_ir.import_graph.lookup(&file.file_path, symbol)?;
    (target.source_file == callee.file_path).then_some(&target.kind)
}

/// Whether no function around `call` binds the name `called` to something else than `callee`.
fn is_unshadowed(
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

fn defines(function: &ParsedCallable, nested_hash: &str) -> bool {
    function.ast.nested.iter().any(|n| n.hash == nested_hash)
}

/// How often the function around `call`, and the functions around that, bind `name`.
pub(super) fn bindings_at(name: &str, call: &CallStatement, file: &TypedFileRecord) -> usize {
    let hash = call.enclosing_function_hash.as_deref().unwrap_or_default();
    bindings_in(name, hash, file)
}

fn bindings_in(name: &str, function_hash: &str, file: &TypedFileRecord) -> usize {
    let has_name = |c: &&ParsedCallable| rules(file.language).simple_name(&c.metadata.name) == name;
    let mut functions = file.callables.iter();
    let Some(function) = functions.find(|c| c.metadata.hash == function_hash) else {
        return 0;
    };
    let parameters = function.metadata.parameters.iter();
    let nested = file.callables.iter().filter(has_name);
    let nested = nested.filter(|c| defines(function, &c.metadata.hash));
    let around = file.callables.iter().filter(|c| defines(c, function_hash));
    parameters.filter(|p| p.name == name).count()
        + count_bindings(&function.ast.statements, name)
        + nested.count()
        + around
            .map(|c| bindings_in(name, &c.metadata.hash, file))
            .sum::<usize>()
}

/// The declared class of `object`, or the one in `object = Class(..)`, and the file that names it.
/// `None` if `object` can be something else at `call`.
fn class_of<'a>(
    object: &str,
    call: &'a CallStatement,
    file: &'a TypedFileRecord,
    project_ir: &'a ProjectIR,
) -> Option<(&'a str, &'a TypedFileRecord)> {
    // Assignments know their function by its header only.
    let mut calls = file.call_statements.iter().map(|c| &c.metadata);
    let is_ambiguous = calls.any(|c| {
        c.enclosing_function_name == call.enclosing_function_name
            && c.enclosing_function_hash != call.enclosing_function_hash
    });
    let bindings = bindings_at(object, call, file);
    if object.contains('.') || is_ambiguous || bindings > 1 {
        return None;
    }
    if let Some(class) = call.invoked_on.as_deref().filter(|class| *class != "any") {
        return Some((class, file));
    }
    let own = call.enclosing_function_name.as_ref().and_then(|function| {
        file.assignments.get(&AssignmentKey {
            scope: Scope::Function(function.clone()),
            variable_name: object.to_string(),
        })
    });
    let (assignment, file) = match own {
        Some(own) => (own, file),
        None if declares(object, file) => declaration(object, file, project_ir, MAX_STEPS)?,
        None => return None,
    };
    let value = assignment.value.trim();
    let (class, _) = value.split_once('(')?;
    // Not `Class(..).other()`.
    let mut depth = 0;
    let end = value.find(|c| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        c == ')' && depth == 0
    });
    (end == Some(value.len() - 1)).then_some((class.trim(), file))
}
