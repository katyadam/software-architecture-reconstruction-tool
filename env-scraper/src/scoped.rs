//! Scraped env entries that remember which directory they configure, so a
//! service reads its own value and not a same-named one of another service.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::merge::merge;
use crate::parsers::EnvEntry;

/// Every scraped entry of a project, looked up per source file.
#[derive(Debug, Default)]
pub struct ScopedEnv {
    entries: Vec<EnvEntry>,
    merged: HashMap<String, String>,
    contested: HashSet<String>,
}

/// How near an owner is to a file: directory depth, then, for owners found by
/// service name, how early the name appears in the path. Higher is nearer.
pub type Nearness = (usize, Reverse<usize>);

/// An entry in scope of a file.
#[derive(Debug, Clone, Copy)]
pub struct OwnValue<'a> {
    pub name: &'a str,
    pub value: &'a str,
    pub nearness: Nearness,
}

impl ScopedEnv {
    pub fn scrape(root: &Path) -> Self {
        Self::new(crate::entries(root))
    }

    pub fn new(mut entries: Vec<EnvEntry>) -> Self {
        entries.retain(|e| e.priority > 0);
        let merged: HashMap<String, String> = merge(entries.clone())
            .entries
            .into_iter()
            .map(|e| (e.name, e.value))
            .collect();
        let contested = entries
            .iter()
            .filter(|e| merged[&e.name] != e.value)
            .map(|e| e.name.clone())
            .collect();
        Self {
            entries,
            merged,
            contested,
        }
    }

    /// Puts the scraped values below the user's `constants`: names the user set are
    /// dropped here, names with one value everywhere are added there. What is left
    /// contested must be looked up per file.
    pub fn layer_under(mut self, constants: &mut HashMap<String, String>) -> Self {
        self.entries.retain(|e| !constants.contains_key(&e.name));
        let scoped = Self::new(self.entries);
        for (name, value) in &scoped.merged {
            if !scoped.contested.contains(name) {
                constants.insert(name.clone(), value.clone());
            }
        }
        scoped
    }

    pub fn contains(&self, name: &str) -> bool {
        self.merged.contains_key(name)
    }

    /// Number of distinct names.
    pub fn len(&self) -> usize {
        self.merged.len()
    }

    pub fn is_empty(&self) -> bool {
        self.merged.is_empty()
    }

    /// Names with several values, each with the one `file` should read.
    pub fn contested_for(&self, file: &str) -> HashMap<String, String> {
        if self.contested.is_empty() {
            return HashMap::new();
        }
        let mut values = self.for_file(file);
        values.retain(|name, _| self.contested.contains(name));
        values
    }

    /// Every name with the value `file` should read: its own, else the merged one.
    pub fn for_file(&self, file: &str) -> HashMap<String, String> {
        let mut values = self.merged.clone();
        for own in self.own(file) {
            values.insert(own.name.to_string(), own.value.to_string());
        }
        values
    }

    /// The entries in scope of `file`, one per name, nearest owner first, then by name.
    /// Empty values are templates to fill in and own nothing.
    /// Equal owners fall back to the merge rules: priority, then discovery order.
    // ponytail: an env file beside the sources (`svc/config/.env`) owns nothing in
    // `svc/src`; pass the configured service directories in if that layout matters.
    pub fn own(&self, file: &str) -> Vec<OwnValue<'_>> {
        let file = file.replace('\\', "/");
        let dirs: Vec<&str> = components(parent(&file));
        let mut in_scope: Vec<(Nearness, &EnvEntry)> = self
            .entries
            .iter()
            .filter(|e| !e.value.is_empty())
            .filter_map(|e| Some((nearness(e, &dirs)?, e)))
            .collect();
        in_scope.sort_by_key(|(near, e)| (Reverse(*near), e.name.as_str(), Reverse(e.priority)));
        let mut seen = HashSet::new();
        in_scope.retain(|(_, e)| seen.insert(e.name.as_str()));
        in_scope
            .into_iter()
            .map(|(nearness, e)| OwnValue {
                name: &e.name,
                value: &e.value,
                nearness,
            })
            .collect()
    }
}

/// Nearness of `entry` to a file in `dirs`. It configures its owner directory, or
/// a directory named like its compose service below that (below the compose file
/// for an image). A name may be as common as `app`, so a match by name counts as
/// one level below its base only: an env file in the service itself still wins.
fn nearness(entry: &EnvEntry, dirs: &[&str]) -> Option<Nearness> {
    let source = entry.source_path.replace('\\', "/");
    let owner = entry.owner_dir.as_ref().map(|dir| dir.replace('\\', "/"));
    let base = components(owner.as_deref().unwrap_or(parent(&source)));
    let below = dirs.strip_prefix(base.as_slice())?;
    entry
        .service
        .as_deref()
        .and_then(|service| below.iter().position(|dir| *dir == service))
        .map(|at| (base.len() + 1, Reverse(at)))
        .or(owner.is_some().then_some((base.len(), Reverse(0))))
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn components(dir: &str) -> Vec<&str> {
    dir.split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::parse_from_memory;

    fn value(env: &ScopedEnv, file: &str, name: &str) -> String {
        env.for_file(file)[name].clone()
    }

    #[test]
    fn nearest_env_file_wins_and_others_fall_back() {
        let env = ScopedEnv::new(parse_from_memory(&[
            ("p/.env", "URL=root\nONE=1"),
            ("p/a/sample.env", "URL=a"),
            ("p/b/sample.env", "URL=b\nONLY_B=x"),
            ("p/e/sample.env", "URL="),
        ]));
        assert_eq!(value(&env, "p/e/s.py", "URL"), "root");
        assert_eq!(value(&env, "p/a/src/s.py", "URL"), "a");
        assert_eq!(value(&env, "p/b/src/s.py", "URL"), "b");
        assert_eq!(value(&env, "p/c/src/s.py", "URL"), "root");
        assert_eq!(value(&env, "p/a/src/s.py", "ONLY_B"), "x");
        // `ab` is not below `a`.
        assert_eq!(value(&env, "p/ab/s.py", "URL"), "root");
        assert_eq!(env.contested_for("p/a/s.py").len(), 1);
    }

    #[test]
    fn compose_block_belongs_to_its_service() {
        let compose = "services:
  a:
    image: a
    environment: {URL: for-a}
  second:
    build: {context: ./b}
    environment: {URL: for-b}
  far:
    build: ../c
    environment: {URL: for-c}
  elsewhere:
    image: x
    environment: {URL: for-x}
";
        let env = ScopedEnv::new(parse_from_memory(&[("p/d/docker-compose.yml", compose)]));
        assert_eq!(value(&env, "p/d/a/s.py", "URL"), "for-a");
        assert_eq!(value(&env, "p/d/b/s.py", "URL"), "for-b");
        assert_eq!(value(&env, "p/c/s.py", "URL"), "for-c");
        assert!(env.own("p/z/s.py").is_empty());
    }

    #[test]
    fn common_service_name_does_not_claim_other_services() {
        let compose = "services:
  app:
    build: ./alpha
    environment: {URL: for-alpha}
  db:
    image: db
    environment: {URL: for-db}
";
        let env = ScopedEnv::new(parse_from_memory(&[
            ("p/docker-compose.yml", compose),
            ("p/beta/sample.env", "URL=for-beta"),
        ]));
        assert_eq!(value(&env, "p/alpha/app/s.py", "URL"), "for-alpha");
        assert_eq!(value(&env, "p/beta/app/s.py", "URL"), "for-beta");
        assert_eq!(value(&env, "p/beta/db/s.py", "URL"), "for-beta");
    }

    #[test]
    fn user_constants_stay_and_contested_names_are_not_shared() {
        let env = ScopedEnv::new(parse_from_memory(&[
            ("p/a/.env", "URL=x\nB=y\nC=1"),
            ("p/b/.env", "URL=z\nC=2"),
        ]));
        let mut constants = HashMap::from([("URL".to_string(), "mine".to_string())]);
        let env = env.layer_under(&mut constants);
        assert_eq!(constants["URL"], "mine");
        assert_eq!(constants["B"], "y");
        assert!(!constants.contains_key("C"));
        assert!(!env.contains("URL") && env.contains("B") && env.contains("C"));
    }
}
