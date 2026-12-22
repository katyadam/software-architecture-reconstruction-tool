//! Route facts of annotated Java types: each type is a router named by its dotted path.

use std::collections::HashSet;
use std::sync::OnceLock;

use models::{Endpoint, Import, RouteFact, Scope, ir::syntax::DeclaredTypes};
use tree_sitter::{Query, QueryCursor, StreamingIterator, Tree};

use crate::extraction::{
    constants::qualify,
    endpoints::{
        annotations::{
            distinct_capped, get_annotations_from_modifiers, is_named, is_subresource_locator,
            path_values,
        },
        declaring_type::{DeclaringType, declaring_type},
    },
    queries::ENDPOINTS_QUERY,
    type_names::{explicit_import, in_package, own_type, source_file, wildcard_candidates},
};

/// The application itself: class-level prefixes attach their type to it.
const APPLICATION: &str = "";

/// Prefixes of the types with annotated methods, and what their locators attach.
pub fn route_facts(
    tree: &Tree,
    code: &str,
    imports: &[Import],
    types: &DeclaredTypes,
) -> Vec<RouteFact> {
    static QUERY: OnceLock<Query> = OnceLock::new();
    let query = QUERY.get_or_init(|| {
        Query::new(&tree_sitter_java::LANGUAGE.into(), ENDPOINTS_QUERY)
            .expect("Failed to compile Java Endpoints Query")
    });
    let mut seen = HashSet::new();
    let mut facts = Vec::new();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
    while let Some(m) = matches.next() {
        let node = |name: &str| {
            let index = query.capture_index_for_name(name)?;
            m.captures.iter().find(|c| c.index == index).map(|c| c.node)
        };
        let (Some(method), Some(modifiers), Some(return_type)) =
            (node("callable"), node("modifiers"), node("return_type"))
        else {
            continue;
        };
        let Some(owner) = declaring_type(method, code) else {
            continue;
        };
        if seen.insert(owner.path.clone()) {
            facts.extend(class_prefixes(&owner));
        }
        let annotations = get_annotations_from_modifiers(modifiers, code);
        if is_subresource_locator(&annotations) {
            let located = &code[return_type.byte_range()];
            facts.extend(locator_facts(
                &owner.path,
                located,
                &annotations,
                types,
                imports,
            ));
        }
    }
    facts
}

/// One fact per `@RequestMapping` / `@Path` value of a type.
fn class_prefixes(owner: &DeclaringType) -> Vec<RouteFact> {
    let values = owner
        .annotations
        .iter()
        .filter(|a| is_named(a, "@RequestMapping") || is_named(a, "@Path"))
        .flat_map(|a| path_values(a));
    distinct_capped(values, "class prefixes")
        .into_iter()
        .map(|prefix| RouteFact::Attach {
            scope: Scope::Global,
            parent: APPLICATION.to_string(),
            child: owner.path.clone(),
            prefix: prefix.to_string(),
        })
        .collect()
}

/// The type a locator of `parent` returns is served under `parent` + the locator's path.
fn locator_facts(
    parent: &str,
    return_type: &str,
    annotations: &[String],
    types: &DeclaredTypes,
    imports: &[Import],
) -> Vec<RouteFact> {
    let Some(located) = located_type(return_type) else {
        return vec![];
    };
    annotations
        .iter()
        .filter(|a| is_named(a, "@Path"))
        .flat_map(|a| path_values(a))
        .filter_map(|prefix| {
            let (scope, parent, prefix) = (Scope::Global, parent.to_string(), prefix.to_string());
            if let Some(child) = own_type(types, &located, &parent) {
                return Some(RouteFact::Attach {
                    scope,
                    parent,
                    child,
                    prefix,
                });
            }
            let (paths, child) = elsewhere(&located, &types.package, imports)?;
            Some(RouteFact::AttachModule {
                scope,
                parent,
                paths,
                child,
                prefix,
            })
        })
        .collect()
}

/// Resource type a locator returns: `Sub`, `Sub<T>` or `Class<Sub>` -> `Sub`.
fn located_type(return_type: &str) -> Option<String> {
    let text: String = return_type.split_whitespace().collect();
    let inner = text
        .strip_prefix("java.lang.")
        .unwrap_or(&text)
        .strip_prefix("Class<")
        .and_then(|t| t.strip_suffix('>'))
        .unwrap_or(&text);
    let name = inner.split('<').next()?;
    name.chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
        .then(|| name.to_string())
}

/// Files that may declare type `name`, in Java's order, and its path in them.
// ponytail: a type is looked for in the file named after it, next to this source root; match
// `declared_types` in pass 2 if resources in shared files or modules show up.
fn elsewhere(name: &str, package: &str, imports: &[Import]) -> Option<(Vec<String>, String)> {
    let candidates = match explicit_import(name, imports) {
        Some(imported) => vec![imported],
        None => {
            let mut names = vec![in_package(package, name)];
            names.extend(wildcard_candidates(name, imports));
            names
        }
    };
    let (paths, types): (Vec<_>, Vec<_>) = candidates.iter().filter_map(|n| source_file(n)).unzip();
    Some((paths, types.into_iter().next()?))
}

/// Spell out own-file names in path expressions: `BASE` -> `C.BASE`. Later passes see a
/// file, not the enclosing type.
pub fn qualify_own_constants(
    endpoints: &mut [Endpoint],
    facts: &mut [RouteFact],
    types: &DeclaredTypes,
) {
    for e in endpoints {
        if let (Some(expr), Some(declaring)) = (&mut e.uri_expr, &e.declaring_type) {
            *expr = qualify(expr, declaring, types);
        }
    }
    for fact in facts {
        match fact {
            // The annotation writing the prefix is on the child for a class-level one.
            RouteFact::Attach {
                parent,
                child,
                prefix,
                ..
            } if parent == APPLICATION => *prefix = qualify(prefix, child, types),
            RouteFact::Attach { parent, prefix, .. }
            | RouteFact::AttachModule { parent, prefix, .. } => {
                *prefix = qualify(prefix, parent, types)
            }
            RouteFact::Own { .. } => {}
        }
    }
}
