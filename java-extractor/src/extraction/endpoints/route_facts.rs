//! Route facts of annotated Java types: each type is a router named by its dotted path.

use std::collections::HashSet;
use std::sync::OnceLock;

use models::{
    Endpoint, Import, RouteFact, Scope,
    ir::{language::Language, project::TypedFileRecord, syntax::DeclaredTypes},
};
use tree_sitter::{Query, QueryCursor, StreamingIterator, Tree};

use crate::extraction::{
    constants::{qualify, qualify_inherited},
    endpoints::{
        annotations::{
            distinct_capped, get_annotations_from_modifiers, is_named, is_subresource_locator,
            path_values,
        },
        declaring_type::{DeclaringType, declaring_type},
    },
    queries::ENDPOINTS_QUERY,
    type_names::{explicit_import, in_package, own_type, wildcard_candidates},
};

/// The application itself: class-level prefixes attach their type to it.
const APPLICATION: &str = "";
/// The JAX-RS application: root resources attach to it, see `application_paths`.
pub(super) const JAX_RS_APPLICATION: &str = "@ApplicationPath";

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
    let has = |name: &str| owner.annotations.iter().any(|a| is_named(a, name));
    // A client interface has the paths of another application.
    let is_resource = has("@Path") && !has("@RegisterRestClient");
    let parent = if is_resource {
        JAX_RS_APPLICATION
    } else {
        APPLICATION
    };
    let values = owner
        .annotations
        .iter()
        .filter(|a| is_named(a, "@RequestMapping") || is_named(a, "@Path"))
        .flat_map(|a| path_values(a));
    distinct_capped(values, "class prefixes")
        .into_iter()
        .map(|prefix| RouteFact::Attach {
            scope: Scope::Global,
            parent: parent.to_string(),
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
        .map(|prefix| {
            let (scope, parent, prefix) = (Scope::Global, parent.to_string(), prefix.to_string());
            if let Some(child) = own_type(types, &located, &parent) {
                return RouteFact::Attach {
                    scope,
                    parent,
                    child,
                    prefix,
                };
            }
            RouteFact::AttachType {
                scope,
                parent,
                types: elsewhere(&located, &types.package, imports),
                prefix,
            }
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

/// Qualified names that `name`, not declared in this file, may stand for, in Java's order.
fn elsewhere(name: &str, package: &str, imports: &[Import]) -> Vec<String> {
    match explicit_import(name, imports) {
        Some(imported) => vec![imported],
        None => {
            let mut names = vec![in_package(package, name)];
            names.extend(wildcard_candidates(name, imports));
            names
        }
    }
}

/// Spell out own-file names in path expressions: `BASE` -> `C.BASE`. Later passes see a
/// file, not the enclosing type.
pub fn qualify_own_constants(
    endpoints: &mut [Endpoint],
    facts: &mut [RouteFact],
    types: &DeclaredTypes,
) {
    spell_out(endpoints, facts, &|expr, from| qualify(expr, from, types));
}

/// The same for inherited names, once all files are known.
pub fn qualify_inherited_constants(files: &mut [TypedFileRecord]) {
    for i in 0..files.len() {
        if files[i].language == Language::Java {
            let mut endpoints = std::mem::take(&mut files[i].endpoints);
            let mut facts = std::mem::take(&mut files[i].route_facts);
            spell_out(&mut endpoints, &mut facts, &|expr, from| {
                qualify_inherited(expr, from, &files[i], files)
            });
            (files[i].endpoints, files[i].route_facts) = (endpoints, facts);
        }
    }
}

/// `spell`: the expression, written in the type with this path, with its names spelled out.
fn spell_out(
    endpoints: &mut [Endpoint],
    facts: &mut [RouteFact],
    spell: &dyn Fn(&str, &str) -> String,
) {
    for e in endpoints {
        if let (Some(expr), Some(declaring)) = (&mut e.uri_expr, &e.declaring_type) {
            *expr = spell(expr, declaring);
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
            } if [APPLICATION, JAX_RS_APPLICATION].contains(&parent.as_str()) => {
                *prefix = spell(prefix, child)
            }
            RouteFact::Attach { parent, prefix, .. }
            | RouteFact::AttachType { parent, prefix, .. } => *prefix = spell(prefix, parent),
            RouteFact::AttachModule { .. } | RouteFact::Own { .. } => {}
        }
    }
}
