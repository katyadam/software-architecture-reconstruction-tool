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
    bindings::values_at_calls,
    or_value::{IF_CALL, OR_CALL},
    python::parser::{AWAIT_CALL, ENTERED, parse_expression},
    symbolic::is_none,
};

use super::{method_call::MethodCallIdentificationStrategy, strategy::IdentificationStrategy};
use crate::extraction::module::{MODULE_CALLABLE_NAME, module_hash, module_of};

/// Packages with functions and clients for HTTP requests.
const LIBRARIES: [&str; 11] = [
    "aiohttp",
    "grequests",
    "httpx",
    "niquests",
    "requests",
    "requests_cache",
    "requests_futures",
    "requests_html",
    "requests_oauthlib",
    "requests_toolbelt",
    "urllib3",
];
/// How the names of what makes a client end.
const CLIENTS: [&str; 5] = ["Client", "Manager", "Pool", "Session", "session"];
/// Longest chain of names that is followed.
const MAX_STEPS: usize = 3;

pub fn identify(file: &TypedFileRecord) -> Vec<Sited<RestCall>> {
    if !file.imports.iter().any(is_from_library) {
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
        Some(Expr::Var(name)) => imported(&name, file).is_some_and(is_whole),
        Some(Expr::Attr { object, .. }) => {
            let is_library = |name| {
                let import = imported(name, file).filter(|import| is_whole(import));
                import.is_some_and(|import| import.orig_name.is_empty())
            };
            matches!(&*object, Expr::Var(name) if is_library(name))
                || is_client(&object, file, MAX_STEPS)
        }
        _ => false,
    }
}

/// Is `value` surely a client that a library makes? Not what its methods give:
/// `requests.get(url).json()` is a dictionary.
// ponytail: one that a function, a class or another file of the project makes is not found.
fn is_client(value: &Expr, file: &TypedFileRecord, steps: usize) -> bool {
    let Some(steps) = steps.checked_sub(1) else {
        return false;
    };
    let is_client = |value: &Expr| is_client(value, file, steps);
    match value {
        Expr::Var(name) => module_of(file).is_some_and(|module| {
            let mut values = values_at_calls(&module.ast.statements, name);
            // `None` stands for a value that is not read, like the parameter of a lambda.
            values.retain(|value| !value.is_some_and(is_none));
            let mut values = values.into_iter().peekable();
            values.peek().is_some() && values.all(|value| value.is_some_and(is_client))
        }),
        Expr::StructLiteral {
            type_name: Some(name),
            fields,
        } if name == ENTERED => fields.iter().any(|(_, value)| is_client(value)),
        Expr::Call { name, args, .. }
            if [AWAIT_CALL, IF_CALL, OR_CALL].contains(&name.as_str()) =>
        {
            args.iter().any(is_client)
        }
        Expr::Call { name, receiver, .. } => {
            let import = match receiver.as_deref() {
                None => imported(name, file),
                Some(Expr::Var(module)) => imported(module, file),
                Some(_) => None,
            };
            import.is_some_and(|import| {
                let made = if receiver.is_some() {
                    name
                } else {
                    &import.orig_name
                };
                CLIENTS.iter().any(|end| made.ends_with(end))
            })
        }
        _ => false,
    }
}

fn is_from_library(import: &Import) -> bool {
    let package = import.orig_module.split('.').next();
    package.is_some_and(|package| LIBRARIES.contains(&package))
}

/// Not from a part of the library: `aiohttp.web.get` declares a route.
fn is_whole(import: &Import) -> bool {
    LIBRARIES.contains(&import.orig_module.as_str())
}

/// The import from a library that `name` stands for, if the module gives it no other value.
fn imported<'f>(name: &str, file: &'f TypedFileRecord) -> Option<&'f Import> {
    let mut imports = file.imports.iter().filter(|i| i.codeword == name);
    let import = imports.find(|import| is_from_library(import))?;
    let module = module_of(file)?;
    let mut values = values_at_calls(&module.ast.statements, name).into_iter();
    values.all(|v| v.is_some_and(is_none)).then_some(import)
}
