//! REST calls in the code of the module: scripts, lambdas and arguments of decorators.
//! `CACHE.get("/x")` and `router.get("/x")(f)` are common there, so that only the calls of an
//! HTTP library count.

use models::{
    Import, ParsedCallStatement, RestCall,
    ir::{
        ast::Expr,
        project::{Sited, TypedFileRecord},
    },
};
use statix::{
    bindings::values_of,
    or_value::OR_CALL,
    python::parser::{AWAIT_CALL, ENTERED, parse_expression},
    symbolic::is_none,
};

use super::{method_call::MethodCallIdentificationStrategy, strategy::IdentificationStrategy};
use crate::extraction::module::{MODULE_CALLABLE_NAME, module_hash, module_of};

/// Modules with functions and clients for HTTP requests.
const LIBRARIES: [&str; 9] = [
    "aiohttp",
    "grequests",
    "httpx",
    "niquests",
    "requests",
    "requests_html",
    "requests_oauthlib",
    "requests_toolbelt",
    "urllib3",
];
/// Longest chain of names that is followed.
const MAX_STEPS: usize = 8;

pub fn identify(file: &TypedFileRecord) -> Vec<Sited<RestCall>> {
    let is_used = |import: &Import| LIBRARIES.contains(&import.orig_module.as_str());
    if !file.imports.iter().any(is_used) {
        return vec![];
    }
    let strategy = MethodCallIdentificationStrategy::new();
    let calls = file.call_statements.iter();
    calls
        .filter(|call| {
            let call = &call.metadata;
            call.enclosing_function_name.is_none() && call.enclosing_class_name.is_none()
        })
        .filter_map(|call: &ParsedCallStatement| {
            let mut in_module = call.metadata.clone();
            in_module.enclosing_function_name = Some(MODULE_CALLABLE_NAME.to_string());
            in_module.enclosing_function_hash = Some(module_hash(&file.file_path));
            let restcall = strategy.identify_restcall(&in_module, &file.file_path)?;
            is_request(&in_module.function_name, file).then(|| Sited::at(call, restcall))
        })
        .collect()
}

/// `requests.get`, `get` from `requests`, or a method of a client.
fn is_request(callee: &str, file: &TypedFileRecord) -> bool {
    match parse_expression(callee) {
        Some(Expr::Var(name)) => imported(&name, file).is_some(),
        Some(Expr::Attr { object, .. }) => {
            let is_library = |name| imported(name, file).is_some_and(|i| i.orig_name.is_empty());
            matches!(&*object, Expr::Var(name) if is_library(name))
                || is_client(&object, file, MAX_STEPS)
        }
        _ => false,
    }
}

/// Is `value` an object that a class of a library makes? Not what its methods give:
/// `requests.get(url).json()` is a dictionary.
fn is_client(value: &Expr, file: &TypedFileRecord, steps: usize) -> bool {
    let Some(steps) = steps.checked_sub(1) else {
        return false;
    };
    let is_client = |value: &Expr| is_client(value, file, steps);
    match value {
        Expr::Var(name) => module_of(file).is_some_and(|module| {
            let values = values_of(&module.ast.statements, name);
            values.into_iter().flatten().any(is_client)
        }),
        Expr::StructLiteral {
            type_name: Some(name),
            fields,
        } if name == ENTERED => fields.iter().any(|(_, value)| is_client(value)),
        Expr::Call { name, args, .. } if name == AWAIT_CALL || name == OR_CALL => {
            args.iter().any(is_client)
        }
        Expr::Call { name, receiver, .. } => {
            let (root, class) = match receiver.as_deref() {
                None => (name, imported(name, file).map(|i| i.orig_name.as_str())),
                Some(Expr::Var(module)) => (module, Some(name.as_str())),
                Some(_) => return false,
            };
            imported(root, file).is_some() && class.is_some_and(is_class)
        }
        _ => false,
    }
}

/// `Session`, or `session()`, which makes one.
fn is_class(name: &str) -> bool {
    name == "session" || name.starts_with(char::is_uppercase)
}

/// The import from a library that `name` stands for, if the module gives it no other value.
fn imported<'f>(name: &str, file: &'f TypedFileRecord) -> Option<&'f Import> {
    let mut imports = file.imports.iter().filter(|i| i.codeword == name);
    let import = imports.find(|i| LIBRARIES.contains(&i.orig_module.as_str()))?;
    let module = module_of(file)?;
    let mut values = values_of(&module.ast.statements, name).into_iter();
    values.all(|v| v.is_none_or(is_none)).then_some(import)
}
