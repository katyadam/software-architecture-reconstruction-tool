//! Prepares methods and URL templates so that Pass 3 can evaluate where a URL comes from.

use std::collections::HashSet;

use models::{
    Callable, Import, Namespace, ParsedCallable, RestCall,
    ir::{
        ast::{Expr, Stmt},
        project::{Sited, TypedFileRecord},
    },
};
use statix::{callees::Callees, java::parser::parse_expression, strings::split_concat};

use super::service_lookup::ServiceLookups;
use crate::extraction::{
    calls::type_inference::find_invoked_type,
    initializers::{INITIALIZER, drop_unused, unknown_fields},
    type_imports::TypeIndex,
};

/// Rewrites the service lookups of `file` and binds the helper methods the URLs of `calls`
/// use. Returns the methods of the file, and its initialisers that matter. `method_names`: of the
/// project.
pub(crate) fn prepare(
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
    (index, method_names): (&TypeIndex, &HashSet<&str>),
    calls: &mut [Sited<RestCall>],
) -> Vec<ParsedCallable> {
    let mut methods = file.callables.clone();
    drop_unused(&mut methods, file, calls, method_names);
    let mut helpers = HashSet::new();
    for method in &mut methods {
        let ParsedCallable { metadata, ast } = method;
        let mut lookups = ServiceLookups::new(file, files, index, metadata);
        lookups.rewrite_statements(&mut ast.statements);
        if metadata.name == INITIALIZER {
            let unknown = unknown_fields(metadata, file, &lookups);
            ast.statements.splice(0..0, unknown);
        }
        for call in calls
            .iter_mut()
            .filter(|c| c.function_hash == metadata.hash && is_in_one_class(&c.function_hash, file))
        {
            call.target_uri = lookups.rewrite_template(&call.target_uri);
            for operand in split_concat(&call.target_uri) {
                if let Some(helper) = own_helper(operand, metadata, &file.callables) {
                    ast.statements.insert(0, bind(operand, helper));
                    helpers.insert(helper.metadata.hash.as_str());
                }
            }
        }
    }
    // Only these: a call like `id.toString()` can reach any method of that name.
    for ParsedCallable { metadata, ast } in &mut methods {
        if helpers.contains(metadata.hash.as_str()) {
            ServiceLookups::new(file, files, index, metadata)
                .keep_returned_text(&mut ast.statements);
        }
    }
    methods
}

/// The operands in the target of `call` with a method call, for `generate_target_uris` to find
/// their values under their text.
pub fn call_operands(
    call: &RestCall,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> Vec<(String, Expr)> {
    let template = &call.target_uri;
    let is_caller = |m: &&ParsedCallable| m.metadata.hash == call.function_hash;
    let Some(caller) = file.callables.iter().find(is_caller) else {
        return vec![];
    };
    if !template.contains('(') || !is_in_one_class(&call.function_hash, file) {
        return vec![];
    }
    // As written: assignments are found by it.
    let caller = Callable {
        name: call.function_name.clone(),
        ..caller.metadata.clone()
    };
    let own = file.callables.iter();
    let callees = Callees {
        own: own
            .filter(|m| m.metadata.namespace == caller.namespace)
            .collect(),
        files,
        reaches: &|object, callee| is_reachable(object, &callee.metadata, &caller, file, files),
    };
    split_concat(template)
        .into_iter()
        .filter(|operand| operand.contains('('))
        .filter_map(|operand| {
            let value = callees.resolve(&parse_expression(operand)?);
            Some((operand.to_string(), value))
        })
        .collect()
}

/// Can a call by `caller` on `object`, or without one, reach `callee` of another class?
// ponytail: compares simple names; resolve the types through the imports if two share one.
fn is_reachable(
    object: Option<&Expr>,
    callee: &Callable,
    caller: &Callable,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> bool {
    let target = simple_name(class_of(callee));
    // Services can have classes of the same name.
    let types = files.iter().flat_map(|f| f.declared_types.constants.keys());
    if types.filter(|path| simple_name(path) == target).count() > 1 {
        return false;
    }
    let from = match object {
        None => {
            let is_imported = |import: &Import| {
                let header = callee.name.split('(').next().unwrap_or_default();
                header.split_whitespace().last() == Some(&import.codeword)
                    && import.orig_module.split('.').any(|part| part == target)
            };
            if callee.file_path == file.file_path || file.imports.iter().any(is_imported) {
                return true;
            }
            class_of(caller).to_string()
        }
        Some(Expr::Var(name)) => {
            declared_type(name, caller, file).unwrap_or_else(|| name.to_string())
        }
        Some(_) => return false,
    };
    let from = simple_name(&from);
    from == target || is_subtype(from, target, files) || is_subtype(target, from, files)
}

fn class_of(method: &Callable) -> &str {
    let (Namespace::Class(name) | Namespace::Module(name)) = &method.namespace;
    name
}

/// `a.Outer.Inner<T>` -> `Inner`
fn simple_name(written: &str) -> &str {
    let raw = written.split('<').next().unwrap_or(written);
    raw.rsplit('.').next().unwrap_or(raw)
}

/// Type of the variable or field `name` in `method`.
fn declared_type(name: &str, method: &Callable, file: &TypedFileRecord) -> Option<String> {
    let field = name.strip_prefix("this.");
    match method.parameters.iter().find(|p| p.name == name) {
        Some(parameter) => parameter.datatype.clone(),
        None => find_invoked_type(
            field.unwrap_or(name),
            &field.is_none().then(|| method.name.clone()),
            &Some(class_of(method).to_string()),
            &file.assignments,
        ),
    }
}

/// Does `class` extend or implement `parent`, directly or not?
fn is_subtype(class: &str, parent: &str, files: &[TypedFileRecord]) -> bool {
    let mut pending = vec![class];
    let mut seen = HashSet::new();
    while let Some(class) = pending.pop() {
        if !seen.insert(class) {
            continue;
        }
        let types = files.iter().flat_map(|f| &f.declared_types.supertypes);
        let parents = types.filter(|(path, _)| simple_name(path) == class);
        pending.extend(
            parents
                .flat_map(|(_, written)| written)
                .map(|w| simple_name(w)),
        );
    }
    seen.contains(parent)
}

/// Classes with textually equal methods share the hash: the call can be in either.
pub(crate) fn is_in_one_class(method_hash: &str, file: &TypedFileRecord) -> bool {
    let calls = file.call_statements.iter().map(|c| &c.metadata);
    let mut classes = calls
        .filter(|c| c.enclosing_function_hash.as_deref() == Some(method_hash))
        .map(|c| &c.enclosing_class_name);
    let first = classes.next();
    classes.all(|class| Some(class) == first)
}

/// The method without parameters that the operand `url()` or `this.url()` calls: the only
/// one of that name in the class of `caller`.
fn own_helper<'a>(
    operand: &str,
    caller: &Callable,
    methods: &'a [ParsedCallable],
) -> Option<&'a ParsedCallable> {
    let name = operand
        .strip_prefix("this.")
        .unwrap_or(operand)
        .strip_suffix("()")?;
    let mut named = methods.iter().filter(|m| {
        let header = m.metadata.name.strip_suffix("()").unwrap_or_default();
        m.metadata.namespace == caller.namespace
            && header.rsplit(char::is_whitespace).next() == Some(name)
    });
    named.next().filter(|_| named.next().is_none())
}

/// `<operand> = <helper>()`. The hash names the method: others can have the same header.
fn bind(operand: &str, helper: &ParsedCallable) -> Stmt {
    Stmt::Declaration {
        name: operand.to_string(),
        dtype: helper.metadata.return_type.clone(),
        value: Expr::Call {
            name: helper.metadata.hash.clone(),
            receiver: None,
            args: vec![],
        },
    }
}
