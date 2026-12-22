//! Which configured service a container or a source file belongs to.

use std::collections::{BTreeSet, HashMap};

use models::configuration::ServiceDescription;

/// Names and directory of a configured service.
#[derive(Debug)]
pub struct ServiceKeys {
    names: BTreeSet<String>,
    dir: Vec<String>,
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
        let dir = components(&service.base_dir_path);
        let hosts = service.urls.iter().filter_map(|url| host_label(url));
        let names = hosts
            .chain([service.name.as_str()])
            .chain(dir.last().map(String::as_str))
            .map(normalized)
            .collect();
        Self { names, dir }
    }

    /// Depth of the service directory if `file` lies below it.
    pub fn depth_of(&self, file: &str) -> Option<usize> {
        let mut dirs = components(file);
        dirs.pop();
        let below = self.dir.is_empty() || dirs.windows(self.dir.len()).any(|w| w == self.dir);
        below.then_some(self.dir.len())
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

fn normalized(name: &str) -> String {
    name.to_ascii_lowercase().replace('_', "-")
}

fn components(path: &str) -> Vec<String> {
    path.replace('\\', "/")
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .map(str::to_string)
        .collect()
}
