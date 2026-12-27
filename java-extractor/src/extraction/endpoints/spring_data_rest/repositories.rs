//! The repository interfaces of a file and the operations each of them offers.

use models::{Endpoint, HttpMethod};
use statix::{
    java::method_hash,
    strings::{hash_text, normalize_whitespace},
};
use tree_sitter::{Node, Tree};

use super::{ANNOTATED, PUBLIC, default_path::default_path, is_test};
use crate::{
    extraction::endpoints::annotations::{
        annotation_args, first_string_literal, get_annotations_from_modifiers, is_named,
        is_string_literal, named_arg,
    },
    parsing::parameters::parse_callable_params,
};

/// Every repository interface names a type of it.
const SPRING_DATA: &str = "org.springframework.data.";

/// Annotations that configure a resource. The first one counts where both are present.
const RESOURCES: &[&str] = &["@RepositoryRestResource", "@RestResource"];

/// Supertypes that offer every operation.
// ponytail: `PagingAndSortingRepository` alone has only `findAll` since Spring Data 3; read the
// version from the build file if a project relies on that. A base interface of the project itself
// offers nothing here; resolve it across files if one matters.
const CRUD: &[&str] = &[
    "CrudRepository",
    "ListCrudRepository",
    "PagingAndSortingRepository",
    "JpaRepository",
    "MongoRepository",
    "KeyValueRepository",
    "CassandraRepository",
    "CouchbaseRepository",
    "ElasticsearchRepository",
    "GemfireRepository",
    "GraphRepository",
    "Neo4jRepository",
    "SolrCrudRepository",
];
/// Offers only what the interface declares.
const MARKER: &str = "Repository";
/// Offers `findAll`.
const PAGES: &str = "ListPagingAndSortingRepository";

/// Methods with these names are operations, not queries: the store implements them.
const IMPLEMENTED: &[&str] = &[
    "count",
    "delete",
    "deleteAll",
    "deleteAllById",
    "deleteAllByIdInBatch",
    "deleteAllInBatch",
    "deleteById",
    "deleteInBatch",
    "exists",
    "existsById",
    "findAll",
    "findAllById",
    "findById",
    "findOne",
    "flush",
    "getById",
    "getOne",
    "getReferenceById",
    "insert",
    "save",
    "saveAll",
    "saveAllAndFlush",
    "saveAndFlush",
];

const FIND_ALL: &[&str] = &["findAll"];
const FIND_ONE: &[&str] = &["findById", "findOne"];
const SAVE: &[&str] = &["save"];
const DELETE: &[&str] = &["delete", "deleteById"];
/// Method and path of a resource, with the repository methods that serve it.
const OPERATIONS: &[(HttpMethod, &str, &[&str])] = &[
    (HttpMethod::GET, "", FIND_ALL),
    (HttpMethod::POST, "", SAVE),
    (HttpMethod::GET, "/{id}", FIND_ONE),
    (HttpMethod::PUT, "/{id}", SAVE),
    (HttpMethod::PATCH, "/{id}", SAVE),
    (HttpMethod::DELETE, "/{id}", DELETE),
];

/// A method of the interface.
struct Method<'a> {
    name: &'a str,
    parameters: String,
    /// Types of the parameters, as written.
    types: Vec<&'a str>,
    /// As for a handler: `List<Customer> findByName(String name)`.
    header: String,
    hash: String,
    annotations: Vec<String>,
    /// Default and static methods run their own code: no query stands behind them.
    has_body: bool,
}

struct Repository<'a> {
    name: &'a str,
    /// Of its text; tells apart the operations that no method here declares.
    hash: String,
    path: String,
    /// Simple names of the supertypes.
    supertypes: Vec<&'a str>,
    methods: Vec<Method<'a>>,
}

/// Endpoints of the repositories in a file, without base path and marked for `bind`. Test code
/// serves nothing.
pub(crate) fn repository_endpoints(code: &str, tree: &Tree, file_path: &str) -> Vec<Endpoint> {
    if !code.contains(SPRING_DATA) || is_test(file_path) {
        return vec![];
    }
    let root = tree.root_node();
    // Spring Data ignores nested interfaces unless told otherwise.
    root.named_children(&mut root.walk())
        .filter(|node| node.kind() == "interface_declaration")
        .filter_map(|interface| repository(interface, code))
        .flat_map(|(repository, mark)| {
            let mut endpoints = repository.endpoints();
            for endpoint in &mut endpoints {
                endpoint.file_path = file_path.to_string();
                endpoint.declaring_type = Some(repository.name.to_string());
                endpoint.router_variable = Some(mark.to_string());
            }
            endpoints
        })
        .collect()
}

/// The repository that `interface` declares, with its mark; `None` if it cannot be served or its
/// path is not a literal.
fn repository<'a>(interface: Node, code: &'a str) -> Option<(Repository<'a>, &'static str)> {
    let modifiers = child(interface, "modifiers");
    let annotations = annotations(interface, code);
    let supertypes = supertypes(interface, code);
    let known = supertypes
        .iter()
        .find(|(name, _)| CRUD.contains(name) || [MARKER, PAGES].contains(name));
    let resources = resources(&annotations);
    let is_public = modifiers.is_some_and(|m| child(m, "public").is_some());
    let mark = match resources.is_empty() {
        false => ANNOTATED,
        true if is_public && known.is_some() => PUBLIC,
        true => return None,
    };
    if !is_exported(&resources) || annotations.iter().any(|a| is_named(a, "@NoRepositoryBean")) {
        return None;
    }
    let path = match configured_path(&resources)? {
        "" => default_path(known.and_then(|(_, domain)| *domain)?),
        path => path.to_string(),
    };
    let body = interface.child_by_field_name("body")?;
    let repository = Repository {
        name: &code[interface.child_by_field_name("name")?.byte_range()],
        hash: hash_text(&code[interface.byte_range()]),
        path,
        supertypes: supertypes.iter().map(|(name, _)| *name).collect(),
        methods: body
            .named_children(&mut body.walk())
            .filter_map(|node| method(node, code))
            .collect(),
    };
    Some((repository, mark))
}

fn child<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    node.children(&mut node.walk()).find(|c| c.kind() == kind)
}

fn annotations(declaration: Node, code: &str) -> Vec<String> {
    child(declaration, "modifiers")
        .map(|m| get_annotations_from_modifiers(m, code))
        .unwrap_or_default()
}

/// Simple names of the extended interfaces, each with that of its first type argument.
fn supertypes<'a>(interface: Node, code: &'a str) -> Vec<(&'a str, Option<&'a str>)> {
    let simple = |node: Node| {
        let text = code[node.byte_range()].split('<').next().unwrap_or("");
        text.rsplit('.').next().unwrap_or(text).trim()
    };
    let list = child(interface, "extends_interfaces").and_then(|e| child(e, "type_list"));
    let Some(list) = list else {
        return vec![];
    };
    list.named_children(&mut list.walk())
        .map(|supertype| {
            let arguments = child(supertype, "type_arguments");
            let domain = arguments.and_then(|a| a.named_child(0)).map(simple);
            (simple(supertype), domain)
        })
        .collect()
}

fn method<'a>(node: Node, code: &'a str) -> Option<Method<'a>> {
    if node.kind() != "method_declaration" {
        return None;
    }
    let text = |field| Some(&code[node.child_by_field_name(field)?.byte_range()]);
    let name = text("name")?;
    let parameters = normalize_whitespace(text("parameters")?);
    let list = node.child_by_field_name("parameters")?;
    let types = list
        .named_children(&mut list.walk())
        .filter_map(|p| Some(&code[p.child_by_field_name("type")?.byte_range()]))
        .collect();
    Some(Method {
        name,
        header: format!("{} {name}{parameters}", text("type")?),
        parameters,
        types,
        hash: method_hash(node, code),
        annotations: annotations(node, code),
        has_body: node.child_by_field_name("body").is_some(),
    })
}

/// The annotations that configure a resource, the one that counts first.
fn resources(annotations: &[String]) -> Vec<&str> {
    let named = |name: &&str| annotations.iter().find(|a| is_named(a, name));
    let found = RESOURCES.iter().filter_map(named);
    found.map(String::as_str).collect()
}

fn attribute<'a>(annotation: &'a str, name: &str) -> Option<&'a str> {
    let mut arguments = annotation_args(annotation)
        .into_iter()
        .filter_map(named_arg);
    arguments.find(|(n, _)| *n == name).map(|(_, value)| value)
}

fn is_exported(resources: &[&str]) -> bool {
    let first = resources.first();
    first.and_then(|r| attribute(r, "exported")) != Some("false")
}

/// The configured path segment, `""` without one, `None` if it is no literal.
fn configured_path<'a>(resources: &[&'a str]) -> Option<&'a str> {
    for value in resources.iter().filter_map(|r| attribute(r, "path")) {
        let literal = first_string_literal(value).filter(|_| is_string_literal(value))?;
        let segment = literal.trim().trim_matches('/');
        if !segment.is_empty() {
            return Some(segment);
        }
    }
    Some("")
}

impl Method<'_> {
    /// Does Spring take it for one of the operations `names`?
    fn is_operation(&self, names: &[&str]) -> bool {
        let pages =
            |datatype: &str| matches!(datatype.rsplit('.').next(), Some("Pageable" | "Sort"));
        // `Specification<Customer>`, `Example<Customer>`: a query, not an id.
        let queries = |datatype: &str| datatype.contains('<') || datatype.ends_with("Predicate");
        names.contains(&self.name)
            && match self.types.as_slice() {
                [] => names == FIND_ALL,
                [only] if names == FIND_ALL => pages(only),
                [only] => names != FIND_ONE || !queries(only),
                _ => false,
            }
    }

    fn is_exported(&self) -> bool {
        is_exported(&resources(&self.annotations))
    }

    fn is_query(&self) -> bool {
        !self.has_body
            && (!IMPLEMENTED.contains(&self.name)
                || self.annotations.iter().any(|a| is_named(a, "@Query")))
    }

    fn endpoint(&self, http_method: HttpMethod, uri: String) -> Endpoint {
        Endpoint {
            function_name: self.header.clone(),
            function_hash: self.hash.clone(),
            parameters: parse_callable_params(&self.parameters),
            http_method,
            uri,
            ..Default::default()
        }
    }
}

impl Repository<'_> {
    fn endpoints(&self) -> Vec<Endpoint> {
        let operations = OPERATIONS
            .iter()
            .filter_map(|(method, item, names)| self.operation(*method, item, names));
        let queries = self.methods.iter().filter(|m| m.is_query());
        let searches = queries.filter_map(|method| {
            let path = match configured_path(&resources(&method.annotations))? {
                "" => method.name,
                path => path,
            };
            let uri = format!("/{}/search/{path}", self.path);
            (method.is_exported()).then(|| method.endpoint(HttpMethod::GET, uri))
        });
        operations.chain(searches).collect()
    }

    fn inherits(&self, names: &[&str]) -> bool {
        let offers = |name: &&str| CRUD.contains(name) || *name == PAGES && names == FIND_ALL;
        self.supertypes.iter().any(offers)
    }

    /// The endpoint of an operation, `None` if the repository does not offer it. One hidden
    /// overload hides it: which of them Spring asks depends on its version.
    fn operation(&self, method: HttpMethod, item: &str, names: &[&str]) -> Option<Endpoint> {
        let is_offered = |names: &[&str]| {
            self.inherits(names) || self.methods.iter().any(|m| m.is_operation(names))
        };
        let mut declared = self.methods.iter().filter(|m| m.is_operation(names));
        let is_complete = names != DELETE || is_offered(FIND_ONE);
        if !is_offered(names) || !is_complete || !declared.clone().all(|m| m.is_exported()) {
            return None;
        }
        let uri = format!("/{}{item}", self.path);
        Some(match declared.next() {
            Some(declared) => declared.endpoint(method, uri),
            None => Endpoint {
                function_name: format!("{}.{}", self.name, names[0]),
                function_hash: hash_text(&format!("{}.{}", self.hash, names[0])),
                http_method: method,
                uri,
                ..Default::default()
            },
        })
    }
}
