//! Prepares methods and URL templates so that Pass 3 can evaluate where a URL comes from.

use std::collections::HashSet;

use models::{
    ParsedCallable, RestCall,
    ir::{
        ast::{Expr, Stmt},
        project::{Sited, TypedFileRecord},
    },
};
use statix::strings::split_concat;

use super::service_lookup::ServiceLookups;
use crate::extraction::type_imports::TypeIndex;

/// Rewrites the service lookups of `file` and binds the helper methods the URLs of `calls`
/// use. Returns the methods of the file.
pub(crate) fn prepare(
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
    index: &TypeIndex,
    calls: &mut [Sited<RestCall>],
) -> Vec<ParsedCallable> {
    let mut methods = file.callables.clone();
    let mut helpers = HashSet::new();
    for method in &mut methods {
        let ParsedCallable { metadata, ast } = method;
        let mut lookups = ServiceLookups::new(file, files, index, metadata);
        lookups.rewrite_statements(&mut ast.statements);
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

/// Classes with textually equal methods share the hash: the call can be in either.
fn is_in_one_class(method_hash: &str, file: &TypedFileRecord) -> bool {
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
    caller: &models::Callable,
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
