//! Which files the values come from that an element of the source gets from other code.

use std::collections::{BTreeSet, HashSet};

use crate::configuration::{ServiceDescription, assign_service};

/// The files that give a value together. Empty for no other code: the value is there for
/// everyone who runs the element.
pub type Files = BTreeSet<String>;

/// Files that give an element a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub files: Files,
    /// Whether they give all values that the result needs.
    pub is_known: bool,
    /// Whether the result would be another one without what they give.
    pub is_given: bool,
}

/// The results for one element, each with its origins.
pub type Found<T> = Vec<(T, Vec<Origin>)>;

/// The results for the element of one file.
pub struct Element<T> {
    pub file: String,
    /// With the values that callers of its function pass.
    pub passed: Found<T>,
    /// Without those. Beside passed ones, only for a service whose own callers are not known.
    pub found: Found<T>,
    /// See [`Site::done_in`].
    pub done_in: Vec<(String, Files)>,
}

impl<T> Element<T> {
    /// An element whose results do not tell apart what callers pass.
    pub fn alone(file: &str, found: Found<T>) -> Self {
        Self {
            file: file.to_string(),
            passed: vec![],
            found,
            done_in: vec![],
        }
    }
}

/// An element with a result for each combination of values that other code gives it.
#[derive(Debug, Clone)]
pub struct Site {
    /// The file of the element itself.
    pub file: String,
    /// The index of its first result; the others follow.
    pub first: usize,
    /// How many of them, the first ones, have values that callers pass.
    pub passed: usize,
    /// The origins of each result.
    pub results: Vec<Vec<Origin>>,
    /// Functions, by their file, that do what the element says themselves when it calls them, with
    /// the files that it takes for that: `client.get("/x")` with the request in `get`.
    pub done_in: Vec<(String, Files)>,
}

/// The results, by index, of calls that run a request of the same service: see [`Site::done_in`].
pub fn done_elsewhere(sites: &[Site], services: &[ServiceDescription]) -> HashSet<usize> {
    let owner = |file: &str| assign_service(file, services).map(|service| &service.name);
    let is_done = |site: &&Site| {
        let own = owner(&site.file);
        own.is_some() && site.done_in.iter().any(|(file, _)| owner(file) == own)
    };
    let done = sites.iter().filter(is_done);
    done.flat_map(|site| site.first..site.first + site.results.len())
        .collect()
}

/// Adds `item`; if it is in `found` already, only what is new of its origins.
pub fn add<T: PartialEq, O: PartialEq>(found: &mut Vec<(T, Vec<O>)>, item: T, origins: Vec<O>) {
    match found.iter_mut().find(|(other, _)| *other == item) {
        Some((_, known)) => merge(known, origins),
        None => found.push((item, origins)),
    }
}

pub fn merge<O: PartialEq>(known: &mut Vec<O>, origins: Vec<O>) {
    for origin in origins {
        if !known.contains(&origin) {
            known.push(origin);
        }
    }
}

/// The results of all elements in one list, and the sites among them where an origin matters.
pub fn join_sites<T>(elements: impl IntoIterator<Item = Element<T>>) -> (Vec<T>, Vec<Site>) {
    let (mut joined, mut sites) = (Vec::new(), Vec::new());
    for element in elements {
        let (first, passed) = (joined.len(), element.passed.len());
        let found = element.passed.into_iter().chain(element.found);
        let (items, results): (Vec<T>, Vec<Vec<Origin>>) = found.unzip();
        joined.extend(items);
        if results.iter().flatten().any(|o| !o.files.is_empty()) || !element.done_in.is_empty() {
            sites.push(Site {
                file: element.file,
                first,
                passed,
                results,
                done_in: element.done_in,
            });
        }
    }
    (joined, sites)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_of_the_same_service_are_done_elsewhere() {
        let service = |name: &str| ServiceDescription {
            name: name.into(),
            base_dir_path: name.into(),
            ..Default::default()
        };
        let services = ["alpha", "omega"].map(service);
        for (file, client, expected) in [
            ("alpha/m.py", "alpha/client.py", vec![2, 3]),
            ("alpha/m.py", "omega/client.py", vec![]),
            // Nobody has the request in shared code.
            ("alpha/m.py", "common/client.py", vec![]),
            ("common/m.py", "common/client.py", vec![]),
        ] {
            let site = Site {
                file: file.into(),
                first: 2,
                passed: 0,
                results: vec![vec![], vec![]],
                done_in: vec![(client.into(), Files::new())],
            };
            let mut done: Vec<_> = done_elsewhere(&[site], &services).into_iter().collect();
            done.sort();
            assert_eq!(done, expected, "{file} {client}");
        }
    }
}
