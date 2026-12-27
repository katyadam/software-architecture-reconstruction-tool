//! Which configured service a container or a source file belongs to.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};

use models::configuration::{ServiceDescription, base_match};

/// Names and directory of a configured service.
#[derive(Debug)]
pub struct ServiceKeys {
    names: BTreeSet<String>,
    base: String,
}

impl ServiceKeys {
    /// Keys of all services. A name that several of them have, such as the directory
    /// `app`, stands for none.
    pub fn of(services: &[ServiceDescription]) -> Vec<Self> {
        let mut keys: Vec<Self> = services.iter().map(Self::new).collect();
        let mut count: HashMap<String, usize> = HashMap::new();
        for name in keys.iter().flat_map(|k| &k.names) {
            *count.entry(name.clone()).or_default() += 1;
        }
        for key in &mut keys {
            key.names.retain(|name| count[name] == 1);
        }
        keys
    }

    fn new(service: &ServiceDescription) -> Self {
        let names = Self::names_of(service);
        let base = service.base_dir_path.clone();
        Self { names, base }
    }

    /// The name of the service, of its directory and of its hosts.
    pub fn names_of(service: &ServiceDescription) -> BTreeSet<String> {
        let mut dirs = service.base_dir_path.split(['/', '\\']);
        let dir = dirs.rfind(|c| !matches!(*c, "" | "."));
        let hosts = service.urls.iter().filter_map(|url| host_label(url));
        hosts
            .chain([service.name.as_str()])
            .chain(dir)
            .map(normalized)
            .collect()
    }

    /// Rank of the service directory if `file` lies below it, see `BaseMatch::rank`.
    pub fn rank_of(&self, file: &str) -> Option<(bool, usize, Reverse<usize>)> {
        let (dir, _) = file.rsplit_once(['/', '\\'])?;
        base_match(&self.base, dir).map(|m| m.rank())
    }

    pub fn has_name(&self, name: &str) -> bool {
        self.names.contains(&normalized(name))
    }

    /// Rank and end of the service directory that holds `dir`. Only a match that ends
    /// below the project root counts, whose path is the first `root` bytes of `dir`.
    pub fn end_below(&self, dir: &str, root: usize) -> Option<(usize, Reverse<usize>)> {
        let rank_from = |from: usize| {
            let found = base_match(&self.base, &dir[from..])?;
            Some((found.rank().1, Reverse(from + found.end)))
        };
        let found = rank_from(0)?;
        if found.1.0 > root {
            Some(found)
        } else {
            rank_from(root)
        }
    }
}

/// Index of the one service that any of the container's names stands for.
pub fn sole_owner<'a>(
    container: impl Iterator<Item = &'a String>,
    services: &[ServiceKeys],
) -> Option<usize> {
    let names: Vec<String> = container.map(|n| normalized(n)).collect();
    let mut owners = services
        .iter()
        .enumerate()
        .filter(|(_, s)| names.iter().any(|n| s.names.contains(n)))
        .map(|(at, _)| at);
    owners.next().filter(|_| owners.next().is_none())
}

/// `http://users.prod.svc:80/x` -> `users`. `None` for addresses that name no service.
fn host_label(url: &str) -> Option<&str> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', ':']).next()?;
    let label = host.split('.').next()?;
    let named = label.starts_with(|c: char| c.is_ascii_alphabetic()) && label != "localhost";
    named.then_some(label)
}

pub(crate) fn normalized(name: &str) -> String {
    name.to_ascii_lowercase().replace('_', "-")
}
