//! Which files the values come from that an element of the source gets from other code.

use std::collections::BTreeSet;

/// The files that give a value together. Empty for no other code: the value is there for
/// everyone who runs the element.
pub type Files = BTreeSet<String>;

/// Files that give an element a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub files: Files,
    /// Whether they give all values that the result needs.
    pub is_known: bool,
}

/// The results for one element, each with its origins.
pub type Found<T> = Vec<(T, Vec<Origin>)>;

/// An element with a result for each combination of values that other code gives it.
#[derive(Debug, Clone)]
pub struct Site {
    /// The file of the element itself.
    pub file: String,
    /// The index of its first result; the others follow.
    pub first: usize,
    /// The origins of each result.
    pub results: Vec<Vec<Origin>>,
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
pub fn join_sites<T>(
    elements: impl IntoIterator<Item = (String, Found<T>)>,
) -> (Vec<T>, Vec<Site>) {
    let (mut joined, mut sites) = (Vec::new(), Vec::new());
    for (file, found) in elements {
        let first = joined.len();
        let (items, results): (Vec<T>, Vec<Vec<Origin>>) = found.into_iter().unzip();
        joined.extend(items);
        if results.iter().flatten().any(|o| !o.files.is_empty()) {
            sites.push(Site {
                file,
                first,
                results,
            });
        }
    }
    (joined, sites)
}
