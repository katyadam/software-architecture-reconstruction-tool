//! Which services own files outside every base directory: the files their
//! base-directory files reach through project imports. Language-neutral; the
//! import edges come from each language's rules.

use std::collections::{HashMap, HashSet, VecDeque};

use models::configuration::{Attribution, ServiceDescription, assign_service, base_match};
use models::ir::language::Language;
use models::ir::language_rules::ProjectFiles;
use models::ir::project::{ProjectIR, TypedFileRecord};
use models::ir::project_root;

use crate::language_rules::{LANGUAGES, rules};

pub fn attribute(project: &ProjectIR, services: &[ServiceDescription]) -> Attribution {
    let owned: Vec<(&TypedFileRecord, Option<&ServiceDescription>)> = project
        .files
        .iter()
        .map(|f| (f, assign_service(&f.file_path, services)))
        .collect();
    let mut imported_by: HashMap<String, Vec<String>> = HashMap::new();
    let mut reached_by: HashMap<String, Vec<String>> = HashMap::new();
    let mut used_at_home = HashSet::new();
    let all = import_graph(&project.files.iter().collect::<Vec<_>>());
    for sd in services {
        // Other services' files are neither taken nor followed, and their copies of a
        // shared type or module must not hide the shared one.
        let is_own = |o: &ServiceDescription| std::ptr::eq(o, sd);
        let visible: Vec<&TypedFileRecord> = owned
            .iter()
            .filter(|(_, owner)| owner.is_none_or(is_own))
            .map(|(f, _)| *f)
            .collect();
        let own: HashSet<&str> = owned
            .iter()
            .filter(|(_, owner)| owner.is_some_and(is_own))
            .map(|(f, _)| f.file_path.as_str())
            .collect();
        let graph = import_graph(&visible);
        let seeds = || own.iter().copied().filter(|f| !is_test(f, sd));
        let add = |file: &str, users: &mut HashMap<String, Vec<String>>| {
            if own.contains(file) {
                return;
            }
            let users = users.entry(file.to_string()).or_default();
            if !users.contains(&sd.name) {
                users.push(sd.name.clone());
            }
        };
        let used = imported_by_others(seeds(), &graph);
        used_at_home.extend(used.filter(|to| own.contains(to.as_str())).cloned());
        for file in reached(seeds(), &graph) {
            add(file, &mut imported_by);
        }
        for file in reached(seeds(), &all) {
            add(file, &mut reached_by);
        }
    }
    Attribution::new(imported_by)
        .with_reached(reached_by)
        .with_used_at_home(used_at_home)
}

/// A test file of `sd`: what only tests import is no part of the service.
fn is_test(file: &str, sd: &ServiceDescription) -> bool {
    let file = file.replace('\\', "/");
    // The base directory may also be the project, or lie above it.
    let start = base_match(&sd.base_dir_path, &file).map_or(0, |base| base.end);
    let start = start.max(file.len() - project_root::below(&file).len());
    Language::from_path(&file).is_test_below(&file[start..])
}

/// Importer -> imported files, from every language's rules.
fn import_graph(files: &[&TypedFileRecord]) -> HashMap<String, Vec<String>> {
    let project = ProjectFiles::new(files.iter().map(|f| f.file_path.as_str()));
    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    for language in LANGUAGES {
        let of_language: Vec<&TypedFileRecord> = files
            .iter()
            .copied()
            .filter(|f| f.language == language)
            .collect();
        if of_language.is_empty() {
            continue;
        }
        for (from, to) in rules(language).import_edges(&of_language, &project) {
            graph.entry(from).or_default().push(to);
        }
    }
    graph
}

/// The files that others among `files` import.
fn imported_by_others<'g>(
    files: impl Iterator<Item = &'g str>,
    graph: &'g HashMap<String, Vec<String>>,
) -> impl Iterator<Item = &'g String> {
    files.flat_map(|from| {
        let imported = graph.get(from).into_iter().flatten();
        imported.filter(move |to| *to != from)
    })
}

/// Files reached from `seeds`, without the seeds.
fn reached<'g>(
    seeds: impl Iterator<Item = &'g str>,
    graph: &'g HashMap<String, Vec<String>>,
) -> Vec<&'g str> {
    let mut queue: VecDeque<&str> = seeds.collect();
    let mut seen: HashSet<&str> = queue.iter().copied().collect();
    let mut out = Vec::new();
    while let Some(file) = queue.pop_front() {
        for to in graph.get(file).into_iter().flatten() {
            if seen.insert(to.as_str()) {
                out.push(to.as_str());
                queue.push_back(to.as_str());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_terminate() {
        let edge = |a: &str, b: &str| (a.to_string(), vec![b.to_string()]);
        let g = HashMap::from([edge("x/a.go", "x/b.go"), edge("x/b.go", "x/a.go")]);
        assert_eq!(reached(["x/a.go"].into_iter(), &g), ["x/b.go"]);
    }

    #[test]
    fn test_files_are_told_below_the_base_directory() {
        let sd = ServiceDescription {
            base_dir_path: "shop/order".into(),
            ..Default::default()
        };
        assert!(!is_test("../tests/shop/order/main.go", &sd));
        assert!(is_test("../tests/shop/order/test/main.go", &sd));
    }
}
