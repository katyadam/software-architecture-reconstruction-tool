//! HTTP methods of class-based Django views. A `path(.., View.as_view())` entry does
//! not name them: the handlers of the class and its generic base class do.

use std::collections::{BTreeSet, HashSet};
use std::str::FromStr;

use models::{
    Endpoint, HttpMethod, Import, Namespace, ParsedCallable, ir::project::TypedFileRecord,
};
use statix::import_graph::shared_components;

/// Django REST framework generics: part of the class name -> methods it serves.
const GENERIC_VIEWS: [(&str, &[HttpMethod]); 5] = [
    ("List", &[HttpMethod::GET]),
    ("Retrieve", &[HttpMethod::GET]),
    ("Create", &[HttpMethod::POST]),
    ("Update", &[HttpMethod::PUT, HttpMethod::PATCH]),
    ("Destroy", &[HttpMethod::DELETE]),
];

struct ClassView {
    name: String,
    file: String,
    /// With the hash of the handler, if the class defines one.
    methods: Vec<(HttpMethod, Option<String>)>,
}

/// Replaces the assumed GET of class-based routes by one endpoint per known method.
pub fn set_methods(files: &mut [&mut TypedFileRecord]) {
    let views: Vec<ClassView> = files.iter().flat_map(|file| class_views(file)).collect();
    for file in files.iter_mut() {
        let endpoints = std::mem::take(&mut file.endpoints);
        file.endpoints = endpoints
            .into_iter()
            .flat_map(|endpoint| with_methods(endpoint, &file.imports, &views))
            .collect();
    }
}

fn with_methods(endpoint: Endpoint, imports: &[Import], views: &[ClassView]) -> Vec<Endpoint> {
    // Other files may have a class of the same name: the imported one, then the nearest.
    let module = imports
        .iter()
        .find(|import| import.codeword == endpoint.function_name)
        .map(|import| import.orig_module.trim_start_matches('.').replace('.', "/"))
        .map(|module| format!("/{module}.py"));
    let rank = |view: &ClassView| {
        let imported = module
            .as_ref()
            .is_some_and(|m| format!("/{}", view.file).ends_with(m));
        (imported, shared_components(&view.file, &endpoint.file_path))
    };
    let candidates = || {
        let named = views.iter().filter(|v| v.name == endpoint.function_name);
        named.filter(|_| endpoint.router_variable.as_deref() == Some("urlpatterns"))
    };
    let best = candidates().map(rank).max();
    let mut views = candidates().filter(|view| Some(rank(view)) == best);
    let (Some(view), None) = (views.next(), views.next()) else {
        return vec![endpoint];
    };
    let with = |(method, handler): &(HttpMethod, Option<String>)| Endpoint {
        http_method: *method,
        function_hash: handler.as_ref().unwrap_or(&endpoint.function_hash).clone(),
        ..endpoint.clone()
    };
    view.methods.iter().map(with).collect()
}

/// Classes of `file` with the methods they serve.
fn class_views(file: &TypedFileRecord) -> Vec<ClassView> {
    let with_methods = file.callables.iter().filter_map(|c| class_of(c));
    let names: BTreeSet<&str> = file
        .entities
        .iter()
        .map(|class| class.name.as_str())
        .chain(with_methods)
        .collect();
    names
        .into_iter()
        .map(|name| {
            let class = file.entities.iter().find(|class| class.name == name);
            // Classes without fields are not recorded: the base is not known.
            let inherited = class.map_or(vec![HttpMethod::GET], |class| {
                class
                    .superclasses
                    .iter()
                    .flat_map(|b| base_methods(b))
                    .collect()
            });
            let inherited = inherited.into_iter().map(|method| (method, None));
            let mut methods: Vec<_> = handlers(name, file).chain(inherited).collect();
            let mut seen = HashSet::new();
            methods.retain(|(method, _)| seen.insert(*method));
            ClassView {
                name: name.to_string(),
                file: file.file_path.clone(),
                methods,
            }
        })
        .filter(|view| !view.methods.is_empty())
        .collect()
}

fn class_of(callable: &ParsedCallable) -> Option<&str> {
    match &callable.metadata.namespace {
        Namespace::Class(name) => Some(name),
        _ => None,
    }
}

/// Methods a base class serves. A base that is not known keeps the assumed GET.
fn base_methods(base: &str) -> Vec<HttpMethod> {
    let name = base.rsplit('.').next().unwrap_or(base);
    if name == "View" {
        return vec![];
    }
    let Some(generic) = name.strip_suffix("APIView") else {
        return vec![HttpMethod::GET];
    };
    let mut rest = generic;
    let mut served = Vec::new();
    for (part, methods) in GENERIC_VIEWS {
        if let Some(after) = rest.strip_prefix(part) {
            rest = after;
            served.extend(methods);
        }
    }
    match rest {
        "" | "Generic" => served,
        // A base class of the project.
        _ => vec![HttpMethod::GET],
    }
}

/// `def get(..)`, `def post(..)` of `class`.
fn handlers<'a>(
    class: &'a str,
    file: &'a TypedFileRecord,
) -> impl Iterator<Item = (HttpMethod, Option<String>)> + 'a {
    file.callables
        .iter()
        .filter(move |c| class_of(c) == Some(class))
        .filter_map(|c| {
            let method = HttpMethod::from_str(c.metadata.name.split('(').next()?).ok()?;
            Some((method, Some(c.metadata.hash.clone())))
        })
}
