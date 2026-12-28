//! The requests of Feign clients: a client has the mappings of its own methods and of those that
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
};

/// Spring Cloud OpenFeign: every mapping-annotated method of a `@FeignClient` interface is a REST
/// call to `<url | http://name><path><mapping>`, in the file of the client.
/// Pass 2: the methods can be in other files.
pub(crate) fn feign_calls(
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
    index: &TypeIndex,
) -> Vec<Sited<RestCall>> {
    let mut calls = Vec::new();
    for (path, client) in &file.declared_types.mapped_interfaces {
        let Some(host) = &client.host else { continue };
        let host = written(host.clone(), file);
        for (class, prefix, method) in methods_of((file, path), index) {
            let start: Vec<PrefixExpr> = std::iter::once(host.clone()).chain(prefix).collect();
            for request in &method.requests {
                let mut call = with_target(request, start.clone(), class, files);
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

/// `request` to its path, written in `class`, behind `parts`.
fn with_target(
    request: &RestCall,
    mut parts: Vec<PrefixExpr>,
    (file, class): Type,
    files: &[TypedFileRecord],
) -> RestCall {
    let path = &request.target_uri;
    // Fallback if a constant stays unresolved: its text, inside the literal.
    let raw = parts
        .iter()
        .map(|part| &part.expr)
        .chain([path])
        .map(|part| first_string_literal(part).unwrap_or(part))
        .fold(String::new(), |url, part| join_url(&url, part));
    let own = qualify(path, class, &file.declared_types);
    parts.push(written(qualify_inherited(&own, class, file, files), file));
    if parts.iter().all(|part| is_string_literal(&part.expr)) {
        parts.clear();
    }
    RestCall {
        target_uri: format!("\"{raw}\""),
        uri_parts: parts,
        ..request.clone()
    }
}

fn written(expr: String, file: &TypedFileRecord) -> PrefixExpr {
    PrefixExpr {
        file_path: file.file_path.clone(),
        expr,
    }
}

/// The mapped methods that `client` declares or inherits, each with the type that declares it and
/// the prefix of that type, or else of the one that extends it.
// ponytail: nearest types first, so with several parents one that is also above another is not
// replaced by it. OpenFeign allows a single parent.
fn methods_of<'a>(
    client: Type<'a>,
    index: &TypeIndex<'a>,
) -> Vec<(Type<'a>, Option<PrefixExpr>, &'a MappedMethod)> {
    // The prefix of a single parent also counts for the client.
    let prefix = match parents(client, index)[..] {
        [parent] => prefix_of(parent),
        _ => None,
    };
    let mut types = vec![(client, prefix)];
    let mut methods: Vec<(Type, Option<PrefixExpr>, &MappedMethod)> = vec![];
    let mut next = 0;
    while let Some((class, heir_prefix)) = types.get(next).cloned() {
        next += 1;
        let (file, path) = class;
        let prefix = prefix_of(class).or(heir_prefix);
        let interface = file.declared_types.mapped_interfaces.get(path);
        let nearer = methods.len();
        for method in interface.into_iter().flat_map(|i| &i.methods) {
            if !(methods[..nearer].iter()).any(|(.., m)| overrides(m, method)) {
                methods.push((class, prefix.clone(), method));
            }
        }
        for parent in parents(class, index) {
            // Copies of an interface can extend each other.
            if !types.iter().any(|(known, _)| is_same_type(*known, parent)) {
                types.push((parent, prefix.clone()));
            }
        }
    }
    methods
}

/// Only those that the project declares, also if an unrelated type has the name of another one.
fn parents<'a>((file, path): Type<'a>, index: &TypeIndex<'a>) -> Vec<Type<'a>> {
    let written = file.declared_types.supertypes.get(path);
    let parent = |name: &String| {
        let (file, path) = resolve(name, file, index)?;
        Some((file, declared(file, &path)?))
    };
    written.into_iter().flatten().filter_map(parent).collect()
}

fn prefix_of((file, path): Type) -> Option<PrefixExpr> {
    let types = &file.declared_types;
    let prefix = types.mapped_interfaces.get(path)?.prefix.as_ref()?;
    Some(written(qualify(prefix, path, types), file))
}

/// Does `method` replace `inherited`? A type variable stands for any type.
fn overrides(method: &MappedMethod, inherited: &MappedMethod) -> bool {
    let mut names = method.signature.iter().zip(&inherited.signature);
    method.signature.len() == inherited.signature.len()
        && names.all(|(own, above)| own == above || above.is_empty())
}
