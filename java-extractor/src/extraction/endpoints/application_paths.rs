//! `@ApplicationPath("/rest")`: the path in front of every root resource of a JAX-RS application.

use std::collections::{BTreeMap, BTreeSet};

use models::RouteFact;
use models::configuration::{ServiceDescription, assign_service};
use models::endpoints::PrefixExpr;
use models::ir::project::TypedFileRecord;
use models::ir::syntax::{Application, DeclaredTypes};
use statix::strings::concat_text;
use tree_sitter::Node;

use crate::extraction::constants;
use crate::extraction::endpoints::{
    annotations::{is_named, path_values},
    declaring_type::{TYPE_KINDS, declaring_type},
    route_facts::JAX_RS_APPLICATION,
    spring_data_rest::{is_test, module_root},
};
use crate::extraction::type_imports::{TypeIndex, by_type, resolve};

/// Records the applications that a file declares.
pub fn record(root: Node, code: &str, types: &mut DeclaredTypes) {
    if !code.contains(&JAX_RS_APPLICATION[1..]) {
        return;
    }
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if TYPE_KINDS.contains(&node.kind())
            && let Some(body) = node.child_by_field_name("body")
            && let Some(declared) = declaring_type(body, code)
            && let Some(path) = declared
                .annotations
                .iter()
                .filter(|a| is_named(a, JAX_RS_APPLICATION))
                .find_map(|a| path_values(a).first().map(|path| path.to_string()))
        {
            let mentioned = mentioned(body, code);
            types
                .applications
                .insert(declared.path, Application { path, mentioned });
        }
        stack.extend(node.named_children(&mut node.walk()));
    }
}

/// Names of the types in `body`: `Items` in `Set.of(Items.class)` or `new Items()`.
fn mentioned(body: Node, code: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        if matches!(node.kind(), "type_identifier" | "scoped_type_identifier") {
            names.insert(code[node.byte_range()].to_string());
        }
        stack.extend(node.named_children(&mut node.walk()));
    }
    names
}

/// `(file, path of the type there)`.
type TypeAt<'a> = (&'a str, &'a str);

struct Served<'a> {
    file: &'a str,
    /// Without slashes around it; empty if it adds nothing or the code does not tell it.
    path: String,
    /// The resources that it names; all of them if empty.
    named: BTreeSet<TypeAt<'a>>,
}

/// Puts the path of its application in front of every endpoint of a root resource, also of the
/// subresources that it locates.
pub fn apply(files: &mut [TypedFileRecord], services: &[ServiceDescription]) {
    if files
        .iter()
        .all(|f| f.declared_types.applications.is_empty())
    {
        return;
    }
    let roots = root_resources(files);
    let applications = applications(files, &roots);
    let mut changes = Vec::new();
    for (at, file) in files.iter().enumerate() {
        for (index, endpoint) in file.endpoints.iter().enumerate() {
            let mut paths: Vec<&str> = Vec::new();
            let mut chains = Vec::new();
            for chain in &endpoint.route_prefixes {
                let served = chain.first().map_or(vec![], |root| {
                    let key = (root.file_path.as_str(), root.expr.as_str());
                    let class = roots.get(&key);
                    class.map_or(vec![], |c| serving((key.0, c), &applications, services))
                });
                chains.extend(served.iter().map(|path| below(path, chain)));
                if served.is_empty() {
                    chains.push(chain.clone());
                }
                paths.extend(served.iter().filter(|p| !p.is_empty()));
            }
            if !paths.is_empty() {
                let paths = paths.into_iter().map(|path| format!("/{path}"));
                changes.push((at, index, chains, paths.collect()));
            }
        }
    }
    for (at, index, chains, paths) in changes {
        let endpoint = &mut files[at].endpoints[index];
        endpoint.route_prefixes = chains;
        endpoint.application_paths = paths;
    }
}

/// `chain`, served below `path`.
fn below(path: &str, chain: &[PrefixExpr]) -> Vec<PrefixExpr> {
    let prefix = chain
        .first()
        .filter(|_| !path.is_empty())
        .map(|root| PrefixExpr {
            file_path: root.file_path.clone(),
            expr: format!("\"/{path}\""),
        });
    prefix.into_iter().chain(chain.iter().cloned()).collect()
}

/// `(file, source of its path)` -> type, for every root resource.
fn root_resources(files: &[TypedFileRecord]) -> BTreeMap<(&str, &str), &str> {
    let facts = files
        .iter()
        .flat_map(|f| f.route_facts.iter().map(move |fact| (f, fact)));
    facts
        .filter_map(|(file, fact)| match fact {
            RouteFact::Attach {
                parent,
                child,
                prefix,
                ..
            } if parent == JAX_RS_APPLICATION => {
                Some(((file.file_path.as_str(), prefix.as_str()), child.as_str()))
            }
            _ => None,
        })
        .collect()
}

/// The applications outside test code.
fn applications<'a>(
    files: &'a [TypedFileRecord],
    roots: &BTreeMap<(&'a str, &'a str), &'a str>,
) -> Vec<Served<'a>> {
    let index = by_type(&files.iter().collect::<Vec<_>>());
    let resources: BTreeSet<TypeAt> = roots.iter().map(|((f, _), class)| (*f, *class)).collect();
    let mut found = Vec::new();
    for file in files.iter().filter(|f| !is_test(&f.file_path)) {
        for (class, application) in &file.declared_types.applications {
            let named = application.mentioned.iter().filter_map(|name| {
                let (declaring, path) = resolve(name, file, &index)?;
                let is_it = |r: &&TypeAt| **r == (declaring.file_path.as_str(), path.as_str());
                resources.iter().find(is_it).copied()
            });
            found.push(Served {
                file: &file.file_path,
                path: path_text(&application.path, class, file, files, &index),
                named: named.collect(),
            });
        }
    }
    found
}

/// `Paths.REST + "/*"` -> `rest`.
fn path_text<'a>(
    expr: &str,
    class: &str,
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
    index: &TypeIndex<'a>,
) -> String {
    let text = concat_text(expr, &mut |name| {
        constants::text(name, class, "", file, files, index)
    });
    let text = text.unwrap_or_default();
    let text = text.trim();
    text.strip_suffix("/*")
        .unwrap_or(text)
        .trim_matches('/')
        .to_string()
}

/// Paths of the applications that serve `resource`: those of its module, else of its service.
/// Of several, those that name it and the only one that names none.
fn serving<'a>(
    resource: TypeAt,
    applications: &'a [Served],
    services: &[ServiceDescription],
) -> Vec<&'a str> {
    let service = |file: &str| assign_service(file, services).map(|s| &s.name);
    let (module, own) = (module_root(resource.0), service(resource.0));
    let (in_module, elsewhere): (Vec<_>, Vec<_>) = applications
        .iter()
        .filter(|a| module_root(a.file) == module || own.is_some() && service(a.file) == own)
        .partition(|a| module_root(a.file) == module);
    let near = if in_module.is_empty() {
        elsewhere
    } else {
        in_module
    };
    let is_only_open = near.iter().filter(|a| a.named.is_empty()).count() == 1;
    near.iter()
        .filter(|a| {
            near.len() == 1 || a.named.contains(&resource) || is_only_open && a.named.is_empty()
        })
        .map(|a| a.path.as_str())
        .collect()
}
