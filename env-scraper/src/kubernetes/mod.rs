//! Env values of the configured services, from the Kubernetes manifests of a project.

mod manifests;
pub(crate) mod owner;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use models::configuration::ServiceDescription;

use crate::parsers::SourceKind;
use crate::{discovery, host_names};
use manifests::{Container, EnvSource, Kustomization, Manifests};
use owner::ServiceKeys;

/// A project's larger YAML files are data, not manifests.
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

/// What a manifest says about one variable of a service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deployed {
    Value(String),
    /// Set from a secret: only the name is known.
    Secret,
    /// Set, but the manifests disagree or give no static value.
    Unknown,
}

#[derive(Debug)]
struct ServiceEnv {
    keys: ServiceKeys,
    has_manifest: bool,
    values: BTreeMap<String, Deployed>,
}

/// Deployed env values per configured service.
#[derive(Debug, Default)]
pub struct Deployment {
    services: Vec<ServiceEnv>,
    /// Path of the project, with `/` between and none at the end.
    root: String,
    /// Host name -> the one service it stands for.
    hosts: BTreeMap<String, String>,
}

impl Deployment {
    pub fn read(root: &Path, services: &[ServiceDescription]) -> Self {
        let mut manifests = Manifests::default();
        let mut blocks = vec![];
        for path in discovery::files(root, discovery::DEFAULT_MAX_DEPTH) {
            let yaml = path.file_name().is_some_and(|name| name == "Kustomization")
                || matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("yaml" | "yml")
                );
            let small = || path.metadata().is_ok_and(|m| m.len() <= MAX_MANIFEST_BYTES);
            if yaml
                && small()
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                manifests.read(path.strip_prefix(root).unwrap_or(&path), &text);
                if discovery::classify(&path) == Some(SourceKind::DockerCompose) {
                    blocks.extend(host_names::blocks(&path, &text));
                }
            }
        }
        let root = root.to_string_lossy().replace('\\', "/");
        let mut deployment = Self {
            root: root.trim_end_matches('/').to_string(),
            ..Self::of(&manifests, services)
        };
        deployment.hosts = host_names::owners(&blocks, services, &deployment);
        deployment
    }

    pub fn hosts(&self) -> &BTreeMap<String, String> {
        &self.hosts
    }

    fn of(manifests: &Manifests, services: &[ServiceDescription]) -> Self {
        let keys = ServiceKeys::of(services);
        let mut owned: Vec<Vec<&Container>> = vec![vec![]; keys.len()];
        for container in &manifests.containers {
            // A patch may leave out the other containers of the workload.
            let workload = container.workload.as_ref();
            let workload = workload.filter(|_| !manifests.is_patch(&container.file));
            if let Some(at) = owner::sole_owner(container.names.iter().chain(workload), &keys) {
                owned[at].push(container);
            }
        }
        let services = keys
            .into_iter()
            .zip(owned)
            .map(|(keys, containers)| ServiceEnv {
                keys,
                has_manifest: !containers.is_empty(),
                values: manifests.service_values(&containers),
            })
            .collect();
        Self {
            services,
            ..Self::default()
        }
    }

    /// Index of the service whose directory is nearest to `file`. Services that
    /// share that directory are not told apart: no owner.
    pub fn service_of(&self, file: &str) -> Option<usize> {
        let rank = |s: &ServiceEnv| s.keys.rank_of(file);
        let nearest = self.services.iter().filter_map(rank).max()?;
        let mut owners =
            (0..self.services.len()).filter(|at| rank(&self.services[*at]) == Some(nearest));
        owners.next().filter(|_| owners.next().is_none())
    }

    /// The part of `dir` that names the nearest service directory at or above it, below
    /// the project root. `dir` starts with the project path and has only `/` as separator.
    pub fn service_dir<'d>(&self, dir: &'d str) -> Option<&'d str> {
        if !dir.starts_with(&self.root) {
            return None;
        }
        let ends = self.services.iter();
        let (_, Reverse(end)) = ends
            .filter_map(|s| s.keys.end_below(dir, self.root.len()))
            .max()?;
        Some(&dir[..end])
    }

    /// Whether `name` stands for exactly one configured service.
    pub fn is_sole_name(&self, name: &str) -> bool {
        self.services.iter().any(|s| s.keys.has_name(name))
    }

    pub fn has_manifest(&self, service: usize) -> bool {
        self.services.get(service).is_some_and(|s| s.has_manifest)
    }

    pub fn is_empty(&self) -> bool {
        self.services.is_empty()
    }

    /// Variables of the service that owns `file`.
    pub fn of_file(&self, file: &str) -> impl Iterator<Item = (&String, &Deployed)> {
        self.service_of(file)
            .into_iter()
            .flat_map(|at| &self.services[at].values)
    }

    /// Drops every variable `keep` rejects.
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        for service in &mut self.services {
            service.values.retain(|name, _| keep(name));
        }
    }
}

impl Kustomization {
    fn literals_of<'a>(&'a self, map: &str) -> impl Iterator<Item = (&'a str, &'a str)> {
        let of_map = self.literals.iter().filter(move |(name, _, _)| name == map);
        of_map.map(|(_, k, v)| (k.as_str(), v.as_str()))
    }
}

impl Manifests {
    /// Variables of one service. Kustomize patches count for names the base leaves out.
    fn service_values(&self, containers: &[&Container]) -> BTreeMap<String, Deployed> {
        let (patches, base): (Vec<&Container>, Vec<&Container>) =
            containers.iter().partition(|c| self.is_patch(&c.file));
        let mut values = self.agreed(&base);
        for (name, value) in self.agreed(&patches) {
            values.entry(name).or_insert(value);
        }
        values
    }

    fn is_patch(&self, file: &PathBuf) -> bool {
        self.kustomizations.iter().any(|k| k.patches.contains(file))
    }

    /// One value per variable; containers that disagree leave it unknown.
    fn agreed(&self, containers: &[&Container]) -> BTreeMap<String, Deployed> {
        let mut out = BTreeMap::new();
        for (name, value) in containers.iter().flat_map(|c| self.container_values(c)) {
            out.entry(name)
                .and_modify(|known| {
                    if *known != value {
                        *known = Deployed::Unknown;
                    }
                })
                .or_insert(value);
        }
        out
    }

    /// `env` overrides `envFrom`, and a later entry an earlier one.
    fn container_values(&self, container: &Container) -> BTreeMap<String, Deployed> {
        let mut out = BTreeMap::new();
        for (prefix, map) in &container.env_from {
            for key in self.config_keys(&container.file, map) {
                let value = self.config_value(&container.file, map, &key);
                out.insert(format!("{prefix}{key}"), value);
            }
        }
        for (name, source) in &container.env {
            let value = match source {
                EnvSource::Literal(value) => static_value([value.clone()].into()),
                EnvSource::ConfigKey { map, key } => self.config_value(&container.file, map, key),
                EnvSource::Secret => Deployed::Secret,
                EnvSource::Other => Deployed::Unknown,
            };
            out.insert(name.clone(), value);
        }
        out
    }

    /// Base definitions decide; overlays only fill a key the base leaves out.
    fn config_value(&self, workload: &Path, map: &str, key: &str) -> Deployed {
        let values = |entries: Vec<(&str, &str)>| -> BTreeSet<String> {
            let of_key = entries.into_iter().filter(|(k, _)| *k == key);
            of_key.map(|(_, v)| v.to_string()).collect()
        };
        let base = values(self.base_entries(workload, map));
        static_value(if base.is_empty() {
            values(self.overlay_entries(workload, map))
        } else {
            base
        })
    }

    fn config_keys(&self, workload: &Path, map: &str) -> BTreeSet<String> {
        let base = self.base_entries(workload, map).into_iter();
        base.chain(self.overlay_entries(workload, map))
            .map(|(key, _)| key.to_string())
            .collect()
    }

    /// Entries of the ConfigMaps called `map` that lie nearest to the workload, and of
    /// generators in the kustomization that lists the workload itself.
    fn base_entries(&self, workload: &Path, map: &str) -> Vec<(&str, &str)> {
        let near: Vec<_> = self
            .config_maps
            .iter()
            .filter(|c| c.name == map && !self.is_patch(&c.file))
            .filter_map(|c| Some((shared_depth(workload, &c.file)?, c)))
            .collect();
        let nearest = near.iter().map(|(depth, _)| *depth).max();
        near.iter()
            .filter(|(depth, _)| Some(*depth) == nearest)
            .flat_map(|(_, c)| &c.data)
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .chain(
                self.kustomizations
                    .iter()
                    .filter(|k| k.includes.iter().any(|path| path == workload))
                    .flat_map(|k| k.literals_of(map)),
            )
            .collect()
    }

    /// Entries that kustomizations including the workload add to `map`.
    fn overlay_entries(&self, workload: &Path, map: &str) -> Vec<(&str, &str)> {
        let overlays: Vec<&Kustomization> = self
            .kustomizations
            .iter()
            .filter(|k| self.includes(k, workload, &mut HashSet::new()))
            .collect();
        let literals = overlays.iter().flat_map(|k| k.literals_of(map));
        let patches = self
            .config_maps
            .iter()
            .filter(|c| c.name == map && overlays.iter().any(|k| k.patches.contains(&c.file)))
            .flat_map(|c| &c.data)
            .map(|(k, v)| (k.as_str(), v.as_str()));
        literals.chain(patches).collect()
    }

    fn includes<'a>(
        &'a self,
        kustomization: &'a Kustomization,
        file: &Path,
        seen: &mut HashSet<&'a PathBuf>,
    ) -> bool {
        seen.insert(&kustomization.dir)
            && kustomization.includes.iter().any(|path| {
                path == file
                    || self
                        .kustomizations
                        .iter()
                        .any(|k| k.dir == *path && self.includes(k, file, seen))
            })
    }
}

/// The only value there is, if it needs no further substitution.
fn static_value(values: BTreeSet<String>) -> Deployed {
    let mut values = values.into_iter();
    match (values.next(), values.next()) {
        (Some(v), None) if !v.is_empty() && !["$(", "${", "{{"].iter().any(|t| v.contains(t)) => {
            Deployed::Value(v)
        }
        _ => Deployed::Unknown,
    }
}

/// Leading directories two files share. `None` for files of different top-level
/// directories: those are separate manifest trees.
fn shared_depth(a: &Path, b: &Path) -> Option<usize> {
    let dirs = |p: &Path| p.parent().map_or(0, |d| d.components().count());
    let shared = a
        .components()
        .take(dirs(a))
        .zip(b.components().take(dirs(b)))
        .take_while(|(x, y)| x == y)
        .count();
    (shared > 0 || dirs(a) == 0 || dirs(b) == 0).then_some(shared)
}

#[cfg(test)]
mod tests;
