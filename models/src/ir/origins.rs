//! Which files the values come from that an element of the source gets from other code.

use std::collections::BTreeSet;

/// Each set of files that gives a value together. The empty set stands for no other code: the
/// value is there for everyone who runs the element.
pub type Origins = Vec<BTreeSet<String>>;

/// Of a value that needs no other code.
pub fn no_origin() -> Origins {
    vec![BTreeSet::new()]
}

pub fn merge(origins: &mut Origins, more: &Origins) {
    for files in more {
        if !origins.contains(files) {
            origins.push(files.clone());
        }
    }
}

/// Adds `item`; if it is in `found` already, only its origins.
pub fn add<T: PartialEq>(found: &mut Vec<(T, Origins)>, item: T, origins: &Origins) {
    match found.iter_mut().find(|(other, _)| *other == item) {
        Some((_, known)) => merge(known, origins),
        None => found.push((item, origins.clone())),
    }
}

/// One of the results for an element.
#[derive(Debug, Clone)]
pub struct Variant {
    pub origins: Origins,
    /// Whether the values that its origins give are known.
    pub is_known: bool,
}

/// An element with a result for each combination of values that other code gives it.
#[derive(Debug, Clone)]
pub struct Site {
    /// The file of the element itself.
    pub file: String,
    /// The index of its first result; the others follow.
    pub first: usize,
    pub variants: Vec<Variant>,
}

/// The results of all elements in one list, and the sites among them where an origin matters.
pub fn join_sites<T>(
    elements: impl IntoIterator<Item = (String, Vec<(T, Variant)>)>,
) -> (Vec<T>, Vec<Site>) {
    let (mut results, mut sites) = (Vec::new(), Vec::new());
    for (file, found) in elements {
        let first = results.len();
        let (items, variants): (Vec<T>, Vec<Variant>) = found.into_iter().unzip();
        results.extend(items);
        if variants.iter().any(|v| v.origins != no_origin()) {
            sites.push(Site {
                file,
                first,
                variants,
            });
        }
    }
    (results, sites)
}
