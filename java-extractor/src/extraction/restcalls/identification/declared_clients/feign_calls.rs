//! The requests of Feign and MicroProfile clients: a client has the mappings of its own methods and of those that
//! it inherits.

use models::{
    RestCall,
    endpoints::PrefixExpr,
    ir::{
        project::{Sited, TypedFileRecord},
        syntax::MappedMethod,
    },
};
use statix::strings::join_url;

use crate::extraction::{
    calls::targets::{Type, declared, is_same_type},
    constants::{qualify, qualify_inherited},
    endpoints::annotations::{first_string_literal, is_string_literal},
    type_imports::{TypeIndex, resolve},
    type_names::own_type,
};

/// Max interfaces above each other that are searched for a prefix; copies can extend each other.
const MAX_LEVELS: usize = 16;

/// Source text and the type that it is written in.
type Written<'a> = (Type<'a>, &'a String);

/// Spring Cloud OpenFeign: every mapping-annotated method of a `@FeignClient` interface is a REST
/// call to `<url | http://name><path><mapping>`, in the file of the client. One with
/// `@RegisterRestClient` and a url is the same.
/// Pass 2: the methods can be in other files.
pub(crate) fn feign_calls(
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
    index: &TypeIndex,
) -> Vec<Sited<RestCall>> {
    let mut calls = Vec::new();
    for (path, client) in &file.declared_types.mapped_interfaces {
        let Some(host) = &client.host else { continue };
        // The proxy of a MicroProfile client puts its own path before each method.
        let own = client
            .prefix
            .as_ref()
            .filter(|_| client.config_key.is_some());
        let own = own.map(|prefix| ((file, path.as_str()), prefix));
        for (class, prefix, method) in methods_of((file, path), index) {
            for request in &method.requests {
                let mut parts = vec![((file, path.as_str()), host)];
                parts.extend(own.or(prefix));
                parts.push((class, &request.target_uri));
                let mut call = with_target(request, &parts, files);
                call.file_path = file.file_path.clone();
                if !std::ptr::eq(class.0, file) {
                    call.source_span = client.span.clone();
                }
                calls.push(call.into());
            }
        }
    }
    calls
}

fn with_target(request: &RestCall, parts: &[Written], files: &[TypedFileRecord]) -> RestCall {
    // Fallback if a constant stays unresolved: its text, inside the literal.
    let texts = parts.iter().map(|(_, part)| part.as_str());
    let raw = texts
        .map(|part| first_string_literal(part).unwrap_or(part))
        .fold(String::new(), |url, part| join_url(&url, part));
    let qualified = parts.iter().map(|((file, class), part)| {
        let own = qualify(part, class, &file.declared_types);
        PrefixExpr {
            file_path: file.file_path.clone(),
            expr: qualify_inherited(&own, class, file, files),
        }
    });
    let is_plain = parts.iter().all(|(_, part)| is_string_literal(part));
    RestCall {
        target_uri: format!("\"{raw}\""),
        uri_parts: qualified.filter(|_| !is_plain).collect(),
        ..request.clone()
    }
}

/// The mapped methods that `client` declares or inherits, each with the type that declares it and
/// the prefix of that type, or else of the one that extends it.
// ponytail: nearest types first, so with several parents one that is also above another is not
// replaced by it. OpenFeign allows a single parent.
fn methods_of<'a>(
    client: Type<'a>,
    index: &TypeIndex<'a>,
) -> Vec<(Type<'a>, Option<Written<'a>>, &'a MappedMethod)> {
    let mut types: Vec<(Type, Option<Written>)> = vec![(client, None)];
    let mut methods: Vec<(Type, Option<Written>, &MappedMethod)> = vec![];
    let mut arguments: Vec<&str> = vec![];
    let mut next = 0;
    while let Some(&(class, heir_prefix)) = types.get(next) {
        next += 1;
        let prefix = prefix_of(class, index).or(heir_prefix);
        if let Some(interface) = class.0.declared_types.mapped_interfaces.get(class.1) {
            let nearer = methods.len();
            for method in &interface.methods {
                let mut nearer = methods[..nearer].iter();
                if !nearer.any(|(.., m)| overrides(m, method, &arguments)) {
                    methods.push((class, prefix, method));
                }
            }
            let is_part = |c: char| c.is_alphanumeric() || c == '_';
            arguments.extend(interface.extends.split(|c| !is_part(c)));
        }
        for parent in parents(class, index) {
            // Copies of an interface can extend each other.
            if !types.iter().any(|(known, _)| is_same_type(*known, parent)) {
                types.push((parent, prefix));
            }
        }
    }
    methods
}

/// Only those that the project declares, also if an unrelated type has the name of another one.
pub(super) fn parents<'a>((file, path): Type<'a>, index: &TypeIndex<'a>) -> Vec<Type<'a>> {
    let written = file.declared_types.supertypes.get(path);
    let parent = |name: &String| {
        if let Some(own) = own_type(&file.declared_types, name, path) {
            return Some((file, declared(file, &own)?));
        }
        let (above, path) = resolve(name, file, index)?;
        // In the same file, a type that is not in scope.
        (!std::ptr::eq(above, file)).then_some((above, declared(above, &path)?))
    };
    written.into_iter().flatten().filter_map(parent).collect()
}

/// The prefix of `class`, or else of the nearest interface above it, if each has a single parent.
fn prefix_of<'a>(class: Type<'a>, index: &TypeIndex<'a>) -> Option<Written<'a>> {
    let parent = |class: &Type<'a>| match parents(*class, index)[..] {
        [parent] => Some(parent),
        _ => None,
    };
    let mut classes = std::iter::successors(Some(class), parent).take(MAX_LEVELS);
    classes.find_map(|class| {
        let interface = class.0.declared_types.mapped_interfaces.get(class.1)?;
        Some((class, interface.prefix.as_ref()?))
    })
}

/// Does `method` replace `inherited`? A type variable stands for one of the type `arguments`.
// ponytail: for any of them, so an overload with another one hides the inherited method.
fn overrides(method: &MappedMethod, inherited: &MappedMethod, arguments: &[&str]) -> bool {
    let mut types = method.signature.iter().zip(&inherited.signature);
    let is_argument = |name: &str| arguments.contains(&name);
    method.signature.len() == inherited.signature.len()
        && types.all(|(own, above)| {
            own == above || own.strip_suffix(above.as_str()).is_some_and(is_argument)
        })
}
