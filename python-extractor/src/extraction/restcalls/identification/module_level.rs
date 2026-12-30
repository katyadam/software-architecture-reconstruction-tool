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
    bindings::values_at_call,
    or_value::{IF_CALL, OR_CALL},
    python::parser::{AWAIT_CALL, ENTERED, parse_expression},
    symbolic::is_none,
};

use super::{method_call::MethodCallIdentificationStrategy, strategy::IdentificationStrategy};
use crate::extraction::module::{MODULE_CALLABLE_NAME, module_hash, module_of};

/// Packages with functions and clients for HTTP requests.
pub(crate) const LIBRARIES: [&str; 11] = [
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
const MAX_NAMES: usize = 3;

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
            let at = call.call_span.start_byte;
            let place = Place { file, at };
            (place.is_request(&in_module.function_name)).then(|| Sited::at(call, restcall))
        })
        .collect()
}

/// The module `file` as a call at byte `at` sees it.
#[derive(Clone, Copy)]
struct Place<'a> {
    file: &'a TypedFileRecord,
    at: u32,
}

impl<'a> Place<'a> {
    /// `requests.get`, `get` from `requests`, or a method of a client.
    fn is_request(self, callee: &str) -> bool {
        let import = |name: &str| self.imported(name).filter(|import| is_whole(import));
        match parse_expression(callee) {
            Some(Expr::Var(name)) => import(&name).is_some(),
            Some(Expr::Attr { object, .. }) => {
                let is_library = |name| import(name).is_some_and(|i| i.orig_name.is_empty());
                matches!(&*object, Expr::Var(name) if is_library(name))
                    || self.is_client(&object, MAX_NAMES)
            }
            _ => false,
        }
    }

    /// Is `value` surely a client that a library makes? Not what its methods give:
    /// `requests.get(url).json()` is a dictionary.
    // ponytail: one that a function, a class or another file of the project makes is not found.
    fn is_client(self, value: &Expr, names_left: usize) -> bool {
        match value {
            Expr::Var(name) => names_left.checked_sub(1).is_some_and(|left| {
                // `None` stands for a value that is not read, like the parameter of a lambda.
                let mut values = self.values(name);
                values.retain(|value| !value.is_some_and(is_none));
                let is_client = |v: &Option<&Expr>| v.is_some_and(|v| self.is_client(v, left));
                !values.is_empty() && values.iter().all(is_client)
            }),
            Expr::StructLiteral {
                type_name: Some(name),
                fields,
            } if name == ENTERED => fields.iter().any(|(_, v)| self.is_client(v, names_left)),
            Expr::Call { name, args, .. }
                if [AWAIT_CALL, IF_CALL, OR_CALL].contains(&name.as_str()) =>
            {
                args.iter().any(|arg| self.is_client(arg, names_left))
            }
            Expr::Call { name, receiver, .. } => {
                let made = match receiver.as_deref() {
                    None => self.imported(name).map(|import| &import.orig_name),
                    Some(Expr::Var(module)) => self.imported(module).map(|_| name),
                    Some(_) => None,
                };
                made.is_some_and(|made| CLIENTS.iter().any(|end| made.ends_with(end)))
            }
            _ => false,
        }
    }

    /// The import from a library that `name` stands for, if nothing else has that name.
    fn imported(self, name: &str) -> Option<&'a Import> {
        let imports = self.file.imports.iter();
        let imports: Vec<_> = imports.filter(|i| i.codeword == name).collect();
        let is_only = imports.iter().all(|import| is_from_library(import))
            && self.values(name).iter().all(|v| v.is_some_and(is_none));
        imports.first().copied().filter(|_| is_only)
    }

    fn values(self, name: &str) -> Vec<Option<&'a Expr>> {
        let module = module_of(self.file).map(|module| &module.ast.statements[..]);
        values_at_call(module.unwrap_or_default(), name, self.at)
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
