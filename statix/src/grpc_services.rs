//! gRPC service definitions of a project: `.proto` files and generated code. They give a
//! service its full name with the proto package, which tells services of one name apart.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use models::grpc_stubs::service_names::simple_name;
use models::ir::{
    language::Language,
    project::TypedFileRecord,
    syntax::{DeclaredTypes, FileRecord, GrpcService},
};

use crate::{import_graph::shared_components, strings::unquote};

/// A record of the services in a `.proto` file; `None` if it has none.
pub fn proto_record(text: &str, file_path: &str) -> Option<FileRecord> {
    let mut package = "";
    let mut language_packages = BTreeMap::new();
    let mut names = Vec::new();
    let statements = statements(text);
    for statement in &statements {
        let mut words = statement.split_whitespace();
        match (words.next(), words.next()) {
            (Some("package"), Some(name)) => package = name,
            (Some("service"), Some(name)) => names.push(name),
            (Some("option"), _) => language_packages.extend(package_option(statement)),
            _ => {}
        }
    }
    let services = names.into_iter().map(|name| GrpcService {
        full_name: match package {
            "" => name.to_string(),
            _ => format!("{package}.{name}"),
        },
        language_packages: language_packages.clone(),
    });
    definitions_record(services.collect(), file_path)
}

/// A record that holds only `services`; `None` without any.
pub fn definitions_record(services: Vec<GrpcService>, file_path: &str) -> Option<FileRecord> {
    (!services.is_empty()).then(|| FileRecord {
        file_path: file_path.to_string(),
        language: Language::Unknown,
        imports: vec![],
        entities: vec![],
        endpoints: vec![],
        callables: vec![],
        call_statements: vec![],
        assignments: HashMap::new(),
        enums: vec![],
        raw_message_edges: vec![],
        raw_restcalls: vec![],
        route_facts: vec![],
        declared_types: DeclaredTypes {
            grpc_services: services,
            ..Default::default()
        },
    })
}

/// A service and the file that defines it.
pub type Definition<'a> = (&'a str, &'a GrpcService);

/// All definitions in `files`, without those of tests.
pub fn definitions(files: &[TypedFileRecord]) -> Vec<Definition<'_>> {
    files
        .iter()
        .filter(|file| !file.language.is_test_path(&file.file_path))
        .flat_map(|file| {
            let services = file.declared_types.grpc_services.iter();
            services.map(|service| (file.file_path.as_str(), service))
        })
        .collect()
}

/// Full name of the service `name` as the file at `path` sees it: services copy definitions,
/// so the nearest of `candidates` count. `None` if they do not agree.
// ponytail: a file without a definition of its own may be nearest to that of a sibling
// service; pass the service roots if two packages of one generated module ever mix so.
pub fn full_name<'a>(
    name: &str,
    path: &str,
    candidates: impl Iterator<Item = Definition<'a>>,
) -> Option<&'a str> {
    let mut nearest = BTreeMap::<usize, BTreeSet<&str>>::new();
    for (file, service) in candidates.filter(|(_, s)| simple_name(&s.full_name) == name) {
        let names = nearest.entry(shared_components(file, path)).or_default();
        names.insert(&service.full_name);
    }
    let names = nearest.into_values().next_back()?;
    names.first().filter(|_| names.len() == 1).copied()
}

/// `java_package` and `com.shop` of `option java_package = "com.shop"`.
fn package_option(statement: &str) -> Option<(String, String)> {
    let (name, value) = statement.trim().strip_prefix("option")?.split_once('=')?;
    let name = name.trim();
    let value = unquote(value.trim())?;
    name.ends_with("_package")
        .then(|| (name.to_string(), value.to_string()))
}

/// The text between `;`, `{` and `}`, without comments.
fn statements(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut rest = text;
    let mut quote = None;
    while let Some(c) = rest.chars().next() {
        let mut taken = c.len_utf8();
        match (quote, c) {
            (None, '/') if rest.starts_with("//") => taken = rest.find('\n').unwrap_or(rest.len()),
            (None, '/') if rest.starts_with("/*") => {
                taken = rest.find("*/").map_or(rest.len(), |at| at + 2);
            }
            (None, ';' | '{' | '}') => out.push(String::new()),
            _ => {
                match (quote, c) {
                    (None, '"' | '\'') => quote = Some(c),
                    (Some(open), _) if open == c => quote = None,
                    // The next character is escaped.
                    (Some(_), '\\') => {
                        taken += rest[taken..].chars().next().map_or(0, char::len_utf8);
                    }
                    _ => {}
                }
                out.last_mut()
                    .into_iter()
                    .for_each(|s| s.push_str(&rest[..taken]));
            }
        }
        rest = &rest[taken..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn services(text: &str) -> Vec<GrpcService> {
        proto_record(text, "a.proto").map_or(vec![], |r| r.declared_types.grpc_services)
    }

    #[test]
    fn reads_package_options_and_services() {
        let text = "syntax = \"proto3\"; // package no;\n/* service No {} */\npackage shop.v1;\n\
                    option go_package = \"x.y//z;z\";\noption java_multiple_files = true;\n\
                    message service_x { string service = 1 [(ex) = \"{\\\"p\\\": \\\"/v1/*\\\"\"]; }\nservice Orders\n{\n rpc A (B) returns (C);\n}";
        let found = services(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].full_name, "shop.v1.Orders");
        let options: Vec<_> = found[0].language_packages.iter().collect();
        assert_eq!(options, [(&"go_package".into(), &"x.y//z;z".into())]);
        assert_eq!(services("service Bare {}")[0].full_name, "Bare");
        assert!(services("package a;").is_empty());
    }

    #[test]
    fn nearest_definitions_must_agree() {
        let service = |name: &str| GrpcService {
            full_name: name.into(),
            language_packages: BTreeMap::new(),
        };
        let (a, b) = (service("a.S"), service("b.S"));
        let known = [("p/x/s.proto", &a), ("p/y/s.proto", &b)];
        let name = |path| full_name("S", path, known.iter().copied());
        assert_eq!(name("p/x/m.go"), Some("a.S"));
        assert_eq!(name("p/z/m.go"), None);
        assert_eq!(full_name("T", "p/x/m.go", known.iter().copied()), None);
    }
}
