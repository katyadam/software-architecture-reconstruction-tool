//! Reverse proxies of `net/http/httputil` as `models::ConfigRoute`. The target may be written
//! where the proxy is made or come from the callers of that function, each with its own path.

mod creations;
mod registrations;
mod tables;
pub(super) mod values;

use std::path::Path;

use models::ir::{language::Language, language_rules::ProjectFiles, project::TypedFileRecord};
use models::{ConfigRoute, RouteTarget, TargetHint};

use creations::{Creation, creations};

use tables::is_entry;
use values::Unknown;

use super::project_types::project::{Place, Project};
use super::shared::operands;

const FRAMEWORK: &str = "go-reverse-proxy";
const HTTPUTIL: &str = "net/http/httputil";
/// Most functions that pass a target on to each other.
const MAX_CALLERS: usize = 4;
/// Most combinations of callers and table entries that are tried for one target.
const MAX_WAYS: usize = 1024;

/// Routes of the reverse proxies in `files`. A target read from the environment stays
/// `${NAME}`. The route lies in the file of the outermost caller that gives the target.
pub fn routes(files: &[TypedFileRecord]) -> Vec<ConfigRoute> {
    routes_with(files, |path| std::fs::read_to_string(path).ok())
}

/// `routes`, reading files with `read`.
fn routes_with(
    files: &[TypedFileRecord],
    read: impl Fn(&Path) -> Option<String>,
) -> Vec<ConfigRoute> {
    let makes_proxies = |f: &TypedFileRecord| f.imports.iter().any(|i| i.orig_module == HTTPUTIL);
    let go: Vec<&TypedFileRecord> = files
        .iter()
        .filter(|f| f.language == Language::Go)
        .collect();
    if !go.iter().any(|f| makes_proxies(f)) {
        return Vec::new();
    }
    let paths = ProjectFiles::new(go.iter().map(|f| f.file_path.as_str()));
    let project = Project::new(&go, &paths, &read);
    let mut out = Vec::new();
    for at in (0..go.len()).filter(|at| makes_proxies(go[*at])) {
        for creation in project.source(at).into_iter().flat_map(creations) {
            for route in routes_of(&creation, &project) {
                if !out.contains(&route) {
                    out.push(route);
                }
            }
        }
    }
    out
}

fn routes_of<'a>(creation: &Creation<'a>, project: &'a Project<'a>) -> Vec<ConfigRoute> {
    let mut out = Vec::new();
    for target in &creation.targets {
        let mut pending = vec![Vec::new()];
        let mut ways = 0..MAX_WAYS;
        while let Some(callers) = pending.pop().filter(|_| ways.next().is_some()) {
            match project.text(*target, &callers) {
                Ok(text) => {
                    // With several targets in one proxy, code decides by path which one gets it.
                    let paths = match creation.targets.len() {
                        1 => project.paths_with_callers(creation.place, &callers),
                        _ => Vec::new(),
                    };
                    let file = outermost(creation.place, &callers).file;
                    out.extend(with_paths(paths).map(|path| ConfigRoute {
                        file_path: file.record.file_path.clone(),
                        owner_root: None,
                        path,
                        // The target may get another path than the gateway.
                        target_path: None,
                        hint: TargetHint::Port,
                        framework: FRAMEWORK.to_string(),
                        target: RouteTarget::Url(text.clone()),
                    }));
                }
                Err(Unknown::Caller | Unknown::Table) => {
                    pending.extend(project.with_callers(creation.place, &callers))
                }
                Err(Unknown::Entry(table)) => {
                    let entries = operands(table.node).into_iter();
                    pending.extend(entries.map(|e| [&callers[..], &[table.at(e)]].concat()))
                }
                Err(Unknown::Value) => {}
            }
        }
    }
    out
}

/// The last call among `callers`, else `first`.
fn outermost<'a>(first: Place<'a>, callers: &[Place<'a>]) -> Place<'a> {
    let mut calls = callers.iter().filter(|caller| !is_entry(caller));
    calls.next_back().copied().unwrap_or(first)
}

fn with_paths(paths: Vec<String>) -> impl Iterator<Item = Option<String>> {
    let unknown = paths.is_empty().then_some(None);
    paths.into_iter().map(Some).chain(unknown)
}

impl<'a> Project<'a> {
    /// `paths`, else those that the calls of the function give the handler it returns.
    fn paths_with_callers(&'a self, place: Place<'a>, callers: &[Place<'a>]) -> Vec<String> {
        let known = self.paths(place, callers);
        known.unwrap_or_else(|| match callers {
            [] => {
                let calls = self.calls_around(place).into_iter();
                calls.filter_map(|c| self.paths(c, &[])).flatten().collect()
            }
            _ => Vec::new(),
        })
    }

    /// `callers`, each time with one more call of the outermost function in it.
    pub(super) fn with_callers(
        &'a self,
        first: Place<'a>,
        callers: &[Place<'a>],
    ) -> Vec<Vec<Place<'a>>> {
        if callers.iter().filter(|caller| !is_entry(caller)).count() >= MAX_CALLERS {
            return Vec::new();
        }
        let calls = self.calls_around(outermost(first, callers)).into_iter();
        calls.map(|call| [callers, &[call]].concat()).collect()
    }
}

#[cfg(test)]
mod tests;
