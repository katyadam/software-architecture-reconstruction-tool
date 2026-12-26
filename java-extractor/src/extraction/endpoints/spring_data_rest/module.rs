//! What the module of a repository says about it: base path and whether it is served.

use std::collections::HashMap;

use models::{
    Endpoint, ParsedCallStatement,
    ir::{language::Language, syntax::FileRecord},
    placeholders::{OPEN, Properties, PropertyScopes, expand_known},
};
use statix::strings::join_url;

use super::{ANNOTATED, PUBLIC, SOURCES, is_test};
use crate::{
    extraction::endpoints::annotations::{first_string_literal, is_string_literal},
    parsing::calls::split_receiver_and_name,
};

const PACKAGE: &str = "org.springframework.data.rest.";
/// Boot binds all spellings; `baseUri` is the name before Spring Data REST 2.4.
const BASE_PATHS: &[&str] = &[
    "spring.data.rest.base-path",
    "spring.data.rest.basePath",
    "spring.data.rest.base-uri",
    "spring.data.rest.baseUri",
];
const DETECTION: &[&str] = &[
    "spring.data.rest.detection-strategy",
    "spring.data.rest.detectionStrategy",
];

/// What the code of one module configures.
#[derive(Default)]
struct Module {
    uses_data_rest: bool,
    /// Argument of `setBasePath`, as written.
    base_path: Option<String>,
    /// Are only repositories with an annotation served, if the code tells it?
    only_annotated: Option<bool>,
    /// Every operation needs an annotation of its own.
    // ponytail: such a module gets no endpoints; read the annotated methods if a project does this.
    hides_methods: bool,
}

/// Puts the base path of the module in front of the repository endpoints in `records`, and
/// removes those that are not served or whose base path is not known.
pub fn bind(records: &mut [FileRecord], scopes: &PropertyScopes) {
    let is_marked = |e: &Endpoint| matches!(e.router_variable.as_deref(), Some(ANNOTATED | PUBLIC));
    if !records.iter().any(|r| r.endpoints.iter().any(is_marked)) {
        return;
    }
    let modules = modules(records);
    for record in records {
        if !record.endpoints.iter().any(is_marked) {
            continue;
        }
        let Some(module) = modules.get(root(&record.file_path)) else {
            continue;
        };
        let properties = scopes.scope(&record.file_path);
        let base = module.base_path(properties);
        record.endpoints.retain_mut(|endpoint| {
            if !is_marked(endpoint) {
                return true;
            }
            let mark = endpoint.router_variable.take();
            let is_served = mark.as_deref() == Some(ANNOTATED) || module.serves_public(properties);
            let Some(base) = base.as_ref().filter(|_| is_served && !module.hides_methods) else {
                return false;
            };
            endpoint.uri = join_url(base, &endpoint.uri);
            true
        });
    }
}

/// Modules by root directory. Test code configures nothing.
fn modules(records: &[FileRecord]) -> HashMap<String, Module> {
    let mut modules: HashMap<String, Module> = HashMap::new();
    for record in records {
        if record.language != Language::Java || is_test(&record.file_path) {
            continue;
        }
        let module = modules
            .entry(root(&record.file_path).to_string())
            .or_default();
        if serves_repositories(record) {
            module.uses_data_rest = true;
            for call in &record.call_statements {
                module.read(call);
            }
        }
    }
    modules
}

/// The directory above `src/main`, else above `src`, else that of the file.
pub(crate) fn root(path: &str) -> &str {
    let is_directory = |at: &usize| *at == 0 || path[..*at].ends_with('/');
    let mut sources = path.rmatch_indices(SOURCES).map(|(at, _)| at);
    let end = sources
        .find(is_directory)
        .or_else(|| path.rfind("/src/"))
        .or_else(|| path.rfind('/'));
    &path[..end.unwrap_or(0)]
}

/// Does this file show that its module serves repositories? `@Description` is of use without that.
fn serves_repositories(record: &FileRecord) -> bool {
    let mut imports = record.imports.iter().map(|i| i.orig_module.as_str());
    imports.any(|name| name.starts_with(PACKAGE) && !name.ends_with(".Description"))
}

impl Module {
    fn read(&mut self, call: &ParsedCallStatement) {
        let argument = call.raw_arguments.first().map_or("", |a| a.trim());
        let name = split_receiver_and_name(&call.metadata.function_name).map(|(_, name)| name);
        match name.unwrap_or_default() {
            "setBasePath" | "setBaseUri" => self.base_path = Some(argument.to_string()),
            "setRepositoryDetectionStrategy" => self.only_annotated = Some(is_limited(argument)),
            "disableDefaultExposure" => self.hides_methods = true,
            "setExposeRepositoryMethodsByDefault" => self.hides_methods |= argument == "false",
            _ => {}
        }
    }

    fn serves_public(&self, properties: Option<&Properties>) -> bool {
        let configured = || {
            let strategy = value(properties, DETECTION);
            strategy.is_some_and(|s| is_limited(&expand_known(s, properties)))
        };
        self.uses_data_rest && !self.only_annotated.unwrap_or_else(configured)
    }

    /// `None` if it is configured, but not known. The code runs after Boot applies the properties.
    fn base_path(&self, properties: Option<&Properties>) -> Option<String> {
        let path = match &self.base_path {
            Some(argument) => {
                let uri = argument.strip_prefix("URI.create(");
                let literal = uri.and_then(|a| a.strip_suffix(')')).unwrap_or(argument);
                let literal = literal.trim();
                first_string_literal(literal).filter(|_| is_string_literal(literal))?
            }
            None => value(properties, BASE_PATHS).unwrap_or_default(),
        };
        let path = expand_known(path, properties);
        // An old `baseUri` with a host does not tell the path that the service itself uses.
        (!path.contains(OPEN) && !path.contains("://"))
            .then(|| format!("/{}", path.trim().trim_matches('/')))
    }
}

fn value<'a>(properties: Option<&'a Properties>, keys: &[&str]) -> Option<&'a str> {
    let properties = properties?;
    keys.iter()
        .find_map(|k| properties.get(*k))
        .map(String::as_str)
}

/// Can this strategy leave out public repositories? `annotated` does, and one that is not known,
/// like a lambda, may.
fn is_limited(strategy: &str) -> bool {
    let name = strategy.trim().to_ascii_lowercase();
    let is_open = |known: &&str| name.ends_with(*known);
    !["default", "all", "visibility"].iter().any(is_open)
}
