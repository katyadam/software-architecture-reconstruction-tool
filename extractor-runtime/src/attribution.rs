//! Which services own files outside every base directory: the files their
//! base-directory files reach through project imports. Language-neutral; the
//! import edges come from each language's rules.

use std::collections::{HashMap, HashSet, VecDeque};

use models::configuration::{Attribution, ServiceDescription, assign_service};
use models::ir::language::Language;
use models::ir::language_rules::ProjectFiles;
use models::ir::project::{ProjectIR, TypedFileRecord};

use crate::language_rules::rules;

const LANGUAGES: [Language; 4] = [
    Language::Java,
    Language::Python,
    Language::Go,
    Language::Unknown,
];

pub fn attribute(project: &ProjectIR, services: &[ServiceDescription]) -> Attribution {
    let graph = import_graph(&project.files);
    let base: HashMap<&str, &ServiceDescription> = project
        .files
        .iter()
        .filter_map(|f| {
            Some((
                f.file_path.as_str(),
                assign_service(&f.file_path, services)?,
            ))
        })
        .collect();
    let mut imported_by: HashMap<String, Vec<String>> = HashMap::new();
    for sd in services {
        let seeds = base
            .iter()
            .filter(|(file, owner)| std::ptr::eq(**owner, sd) && !is_test(file, sd))
            .map(|(file, _)| *file);
        for file in reached(seeds, &graph, |f| base.contains_key(f)) {
            let owners = imported_by.entry(file.to_string()).or_default();
            if !owners.contains(&sd.name) {
                owners.push(sd.name.clone());
            }
        }
    }
    Attribution::new(imported_by)
}

/// A test file of `sd`: what only tests import is no part of the service.
fn is_test(file: &str, sd: &ServiceDescription) -> bool {
    let own = file.strip_prefix(&sd.base_dir_path).unwrap_or(file);
    Language::from_path(file).is_test_path(own)
}

/// Importer -> imported files, from every language's rules.
fn import_graph(files: &[TypedFileRecord]) -> HashMap<String, Vec<String>> {
    let project = ProjectFiles::new(files.iter().map(|f| f.file_path.as_str()));
    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    for language in LANGUAGES {
        let of_language: Vec<&TypedFileRecord> =
            files.iter().filter(|f| f.language == language).collect();
        if of_language.is_empty() {
            continue;
        }
        for (from, to) in rules(language).import_edges(&of_language, &project) {
            graph.entry(from).or_default().push(to);
        }
    }
    graph
}

/// Files under no base directory reached from `seeds`; base-directory files
/// are neither taken nor followed.
fn reached<'g>(
    seeds: impl Iterator<Item = &'g str>,
    graph: &'g HashMap<String, Vec<String>>,
    in_base_dir: impl Fn(&str) -> bool,
) -> Vec<&'g str> {
    let mut queue: VecDeque<&str> = seeds.collect();
    let mut seen: HashSet<&str> = queue.iter().copied().collect();
    let mut out = Vec::new();
    while let Some(file) = queue.pop_front() {
        for to in graph.get(file).into_iter().flatten() {
            if !seen.insert(to.as_str()) || in_base_dir(to) {
                continue;
            }
            out.push(to.as_str());
            queue.push_back(to.as_str());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svc(name: &str) -> ServiceDescription {
        ServiceDescription {
            name: name.into(),
            base_dir_path: format!("shop/cmd/{name}"),
            ..Default::default()
        }
    }

    fn graph(edges: &[(&str, &str)]) -> HashMap<String, Vec<String>> {
        let mut g: HashMap<String, Vec<String>> = HashMap::new();
        for (a, b) in edges {
            g.entry(a.to_string()).or_default().push(b.to_string());
        }
        g
    }

    #[test]
    fn follows_imports_and_stops_at_other_services() {
        let services = [svc("counter"), svc("product")];
        let in_base = |f: &str| assign_service(f, &services).is_some();
        let g = graph(&[
            (
                "shop/cmd/counter/main.go",
                "shop/internal/counter/app/app.go",
            ),
            (
                "shop/internal/counter/app/app.go",
                "shop/internal/counter/grpc/client.go",
            ),
            (
                "shop/internal/counter/app/app.go",
                "shop/cmd/product/api.go",
            ),
            ("shop/cmd/product/api.go", "shop/internal/product/server.go"),
        ]);
        let mut got = reached(["shop/cmd/counter/main.go"].into_iter(), &g, in_base);
        got.sort();
        assert_eq!(
            got,
            [
                "shop/internal/counter/app/app.go",
                "shop/internal/counter/grpc/client.go"
            ]
        );
    }

    #[test]
    fn cycles_terminate() {
        let g = graph(&[
            ("shop/x/a.go", "shop/x/b.go"),
            ("shop/x/b.go", "shop/x/a.go"),
        ]);
        assert_eq!(
            reached(["shop/x/a.go"].into_iter(), &g, |_| false),
            ["shop/x/b.go"]
        );
    }
}
