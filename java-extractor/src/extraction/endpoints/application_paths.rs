//! `@ApplicationPath("/rest")`: the path in front of every root resource of a JAX-RS application.

use std::collections::BTreeSet;

use models::configuration::{ServiceDescription, assign_service};
use models::endpoints::PrefixExpr;
use models::ir::project::TypedFileRecord;
use models::ir::syntax::{Application, DeclaredTypes};
use models::{Endpoint, RouteFact};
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
            types
                .applications
                .insert(declared.path, application(path, body, code));
        }
        stack.extend(node.named_children(&mut node.walk()));
    }
}

/// With the types that `body` names: `Items` in `Set.of(Items.class)` or `new Items()`.
fn application(path: String, body: Node, code: &str) -> Application {
    let (mut mentioned, mut has_class_literal) = (BTreeSet::new(), false);
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        has_class_literal |= node.kind() == "class_literal";
        if matches!(node.kind(), "type_identifier" | "scoped_type_identifier") {
            mentioned.insert(code[node.byte_range()].to_string());
            continue;
        }
        stack.extend(node.named_children(&mut node.walk()));
    }
    Application {
        path,
        mentioned,
        has_class_literal,
    }
}

/// `(file, path of the type there)`.
type TypeAt<'a> = (&'a str, &'a str);
type RootResources<'a> = Vec<(&'a str, TypeAt<'a>)>;

struct Served<'a> {
    file: &'a str,
    /// Without slashes around it; empty if it adds nothing or the code does not tell it.
    path: String,
    named: BTreeSet<TypeAt<'a>>,
    /// It registers nothing itself: its server finds the resources.
    is_open: bool,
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
                    let resource = root_resource(root, chain.len(), endpoint, &roots);
                    resource.map_or(vec![], |r| serving(r, &applications, services))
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

/// The root resource with the path `root`. Two types of a file can have the same one: an endpoint
/// that no locator reaches, with a chain of one, names its type.
fn root_resource<'a>(
    root: &PrefixExpr,
    length: usize,
    endpoint: &Endpoint,
    roots: &RootResources<'a>,
) -> Option<TypeAt<'a>> {
    let mut found = roots.iter().filter(|(path, (file, class))| {
        *path == root.expr
            && *file == root.file_path
            && (length > 1 || endpoint.declaring_type.as_deref() == Some(class))
    });
    let (_, resource) = found.next()?;
    found.next().is_none().then_some(*resource)
}

/// Every root resource, with the source of its path.
fn root_resources(files: &[TypedFileRecord]) -> RootResources<'_> {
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
                let resource = (file.file_path.as_str(), child.as_str());
                Some((prefix.as_str(), resource))
            }
            _ => None,
        })
        .collect()
}

/// The applications outside test code.
fn applications<'a>(files: &'a [TypedFileRecord], roots: &RootResources<'a>) -> Vec<Served<'a>> {
    let index = by_type(&files.iter().collect::<Vec<_>>());
    let mut found = Vec::new();
    for file in files.iter().filter(|f| !is_test(&f.file_path)) {
        for (class, application) in &file.declared_types.applications {
            let named: BTreeSet<TypeAt> = application
                .mentioned
                .iter()
                .filter_map(|name| resolve(name, file, &index))
                .flat_map(|(file, path)| resources_of(file, &path, roots, &index))
                .collect();
            found.push(Served {
                file: &file.file_path,
                path: path_text(&application.path, class, file, files, &index),
                is_open: named.is_empty() && !application.has_class_literal,
                named,
            });
        }
    }
    found
}

/// The root resource that the type `path` is, else those that it implements or extends.
fn resources_of<'a>(
    file: &'a TypedFileRecord,
    path: &str,
    roots: &RootResources<'a>,
    index: &TypeIndex<'a>,
) -> Vec<TypeAt<'a>> {
    let root = |file: &TypedFileRecord, path: &str| {
        let mut resources = roots.iter().map(|(_, resource)| *resource);
        resources.find(|r| *r == (file.file_path.as_str(), path))
    };
    if let Some(own) = root(file, path) {
        return vec![own];
    }
    let supertypes = constants::supertypes(path, file, index).into_iter();
    supertypes.filter_map(|(f, path)| root(f, path)).collect()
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

/// Paths of the applications that serve `resource`: those of its service that name it, and of
/// those nearest to it the only one, or the only one that is open. An application is near in the
/// build module of the resource, or in another one if that has none.
fn serving<'a>(
    resource: TypeAt,
    applications: &'a [Served],
    services: &[ServiceDescription],
) -> Vec<&'a str> {
    let service = |file: &str| assign_service(file, services).map(|s| &s.name);
    let (module, own) = (module_root(resource.0), service(resource.0));
    let is_in_module = |a: &Served| module_root(a.file) == module;
    let reachable: Vec<&Served> = applications
        .iter()
        .filter(|a| service(a.file) == own && (own.is_some() || is_in_module(a)))
        .collect();
    let has_own = reachable.iter().any(|a| is_in_module(a));
    let is_near = |a: &Served| !has_own || is_in_module(a);
    let count = |is: &dyn Fn(&Served) -> bool| reachable.iter().filter(|a| is(a)).count();
    let is_named = |a: &Served| a.named.contains(&resource);
    let is_only = count(&is_named) == 0 && count(&is_near) == 1;
    let is_only_open = count(&|a| is_near(a) && a.is_open) == 1;
    let serves = |a: &Served| is_named(a) || is_near(a) && (is_only || is_only_open && a.is_open);
    let serving = reachable.iter().filter(|a| serves(a));
    serving.map(|a| a.path.as_str()).collect()
}
