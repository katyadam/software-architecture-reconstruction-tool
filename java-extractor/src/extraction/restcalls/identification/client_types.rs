//! Which receiver types are Spring's `RestTemplate` family.

use std::collections::{HashMap, HashSet};

use models::{Import, ir::project::TypedFileRecord};

use crate::extraction::type_imports::{TypeIndex, resolve};

/// Types declared in the project, by the name one file writes -> is it a REST client?
/// A name that is absent is a library type.
pub type ProjectTypes = HashMap<String, bool>;

/// Is the receiver type `written` a REST client? A project type is one if it extends or
/// implements one, or wraps one under a `...RestTemplate` name; a library type is judged by
/// its name.
pub(super) fn is_rest_client(written: &str, project: &ProjectTypes) -> bool {
    project
        .get(written)
        .copied()
        .unwrap_or_else(|| is_library_client(written))
}

/// `RestTemplate`, its interface `RestOperations` and their variants (`OAuth2RestOperations`).
pub(in crate::extraction) fn is_library_client(written: &str) -> bool {
    !is_test_client(written)
        && (written.ends_with("RestTemplate") || written.ends_with("RestOperations"))
}

/// Calls the application under test.
fn is_test_client(written: &str) -> bool {
    written.rsplit('.').next() == Some("TestRestTemplate")
}

/// Judges every receiver type of `file` that the project declares, or that has the name of a client.
pub fn project_types(file: &TypedFileRecord, index: &TypeIndex) -> ProjectTypes {
    file.call_statements
        .iter()
        .filter_map(|call| call.metadata.invoked_on.as_deref())
        .collect::<HashSet<_>>()
        .into_iter()
        .filter(|name| resolve(name, file, index).is_some() || is_foreign(name, file))
        .map(|name| {
            let mut roots = Vec::new();
            library_supertypes(name, file, index, &mut HashSet::new(), &mut roots);
            let is_client = !roots.iter().any(|root| is_test_client(root))
                && (name.ends_with("RestTemplate") || roots.iter().any(|r| is_library_client(r)));
            (name.to_string(), is_client)
        })
        .collect()
}

/// Is `written` another `RestClient` than Spring's, like that of Elasticsearch?
fn is_foreign(written: &str, file: &TypedFileRecord) -> bool {
    let is_spring = |i: &Import| {
        i.orig_module.starts_with("org.springframework.web.client")
            && matches!(i.orig_name.as_str(), "*" | "RestClient")
    };
    written.starts_with("RestClient") && !file.imports.iter().any(is_spring)
}

/// Is the type `written` a library type that `is_wanted` names, or a project type that
/// extends or implements one?
pub(in crate::extraction) fn has_library_type(
    written: &str,
    file: &TypedFileRecord,
    index: &TypeIndex,
    is_wanted: impl Fn(&str) -> bool,
) -> bool {
    let mut roots = Vec::new();
    library_supertypes(written, file, index, &mut HashSet::new(), &mut roots);
    roots.iter().any(|root| is_wanted(root))
}

/// Library types that `name` extends or implements, directly or through project types;
/// `name` itself if the project does not declare it.
fn library_supertypes(
    name: &str,
    file: &TypedFileRecord,
    index: &TypeIndex,
    seen: &mut HashSet<(String, String)>,
    roots: &mut Vec<String>,
) {
    let Some((declaring, path)) = resolve(name, file, index) else {
        roots.push(name.to_string());
        return;
    };
    if seen.insert((declaring.file_path.clone(), path.clone())) {
        let supertypes = declaring.declared_types.supertypes.get(&path);
        for parent in supertypes.into_iter().flatten() {
            library_supertypes(parent, declaring, index, seen, roots);
        }
    }
}
