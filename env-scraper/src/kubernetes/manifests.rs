//! Kubernetes and kustomize YAML -> the facts an env value needs.
//! `kind: Secret` documents are never read.

use std::path::{Component, Path, PathBuf};

use log::debug;
use serde::Deserialize;
use serde_yaml::Value;

/// Where a container takes one variable from.
#[derive(Debug, Clone, PartialEq)]
pub enum EnvSource {
    Literal(String),
    ConfigKey {
        map: String,
        key: String,
    },
    Secret,
    /// Pod fields and other sources without a static value.
    Other,
}

#[derive(Debug)]
pub struct Container {
    pub file: PathBuf,
    /// Container name and image name.
    pub names: Vec<String>,
    /// Name of the workload, if no other container is listed.
    pub workload: Option<String>,
    pub env: Vec<(String, EnvSource)>,
    /// `envFrom` ConfigMaps as `(prefix, map name)`.
    pub env_from: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct ConfigMap {
    pub file: PathBuf,
    pub name: String,
    pub data: Vec<(String, String)>,
}

#[derive(Debug, Default)]
pub struct Kustomization {
    pub dir: PathBuf,
    /// Files and directories it builds on.
    pub includes: Vec<PathBuf>,
    pub patches: Vec<PathBuf>,
    /// ConfigMap generator literals as `(map name, key, value)`.
    pub literals: Vec<(String, String, String)>,
}

#[derive(Debug, Default)]
pub struct Manifests {
    pub containers: Vec<Container>,
    pub config_maps: Vec<ConfigMap>,
    pub kustomizations: Vec<Kustomization>,
}

impl Manifests {
    pub fn read(&mut self, path: &Path, text: &str) {
        let is_kustomization = matches!(
            path.file_name().and_then(|n| n.to_str()),
            Some("kustomization.yaml" | "kustomization.yml" | "Kustomization")
        );
        // Templates (helm) are no YAML: whatever parses before the first error counts.
        for doc in serde_yaml::Deserializer::from_str(text) {
            let Ok(doc) = Value::deserialize(doc) else {
                debug!("kubernetes: {} is not plain YAML", path.display());
                break;
            };
            if is_kustomization {
                self.kustomizations.push(kustomization(path, &doc));
            } else if let Some(items) = doc.get("items").and_then(Value::as_sequence) {
                items.iter().for_each(|item| self.document(path, item));
            } else {
                self.document(path, &doc);
            }
        }
    }

    fn document(&mut self, path: &Path, doc: &Value) {
        match text(doc, "kind") {
            Some("Secret") | None => {}
            Some("ConfigMap") => self.config_maps.extend(config_map(path, doc)),
            Some(_) => self.containers.extend(containers(path, doc)),
        }
    }
}

fn config_map(path: &Path, doc: &Value) -> Option<ConfigMap> {
    Some(ConfigMap {
        file: path.to_owned(),
        name: text(doc.get("metadata")?, "name")?.to_string(),
        data: doc
            .get("data")
            .and_then(Value::as_mapping)?
            .iter()
            .filter_map(|(k, v)| Some((k.as_str()?.to_string(), scalar(v)?)))
            .collect(),
    })
}

fn containers(path: &Path, doc: &Value) -> Vec<Container> {
    let Some(spec) = doc.get("spec") else {
        return vec![];
    };
    let template = |v: &Value| v.get("template").and_then(|t| t.get("spec")).cloned();
    let job = spec.get("jobTemplate").and_then(|j| j.get("spec"));
    let pod = job
        .and_then(template)
        .or_else(|| template(spec))
        .unwrap_or_else(|| spec.clone());
    let listed = list(&pod, "containers");
    let workload = doc.get("metadata").and_then(|m| text(m, "name"));
    let sole = workload.filter(|_| listed.len() == 1);
    listed
        .iter()
        .map(|c| Container {
            file: path.to_owned(),
            names: text(c, "name")
                .into_iter()
                .chain(text(c, "image").map(image_name))
                .map(str::to_string)
                .collect(),
            workload: sole.map(str::to_string),
            env: list(c, "env").iter().filter_map(variable).collect(),
            env_from: list(c, "envFrom").iter().filter_map(env_from).collect(),
        })
        .collect()
}

/// `registry:5000/team/shop-api:v1@sha256:..` -> `shop-api`.
fn image_name(image: &str) -> &str {
    let name = image.rsplit('/').next().unwrap_or(image);
    name.split(['@', ':']).next().unwrap_or(name)
}

fn variable(entry: &Value) -> Option<(String, EnvSource)> {
    let name = text(entry, "name")?.to_string();
    let source = match (entry.get("value"), entry.get("valueFrom")) {
        (Some(value), _) => scalar(value).map_or(EnvSource::Other, EnvSource::Literal),
        (None, Some(from)) => reference(from),
        (None, None) => EnvSource::Other,
    };
    Some((name, source))
}

fn reference(from: &Value) -> EnvSource {
    if from.get("secretKeyRef").is_some() {
        return EnvSource::Secret;
    }
    from.get("configMapKeyRef")
        .and_then(|r| {
            Some(EnvSource::ConfigKey {
                map: text(r, "name")?.to_string(),
                key: text(r, "key")?.to_string(),
            })
        })
        .unwrap_or(EnvSource::Other)
}

fn env_from(entry: &Value) -> Option<(String, String)> {
    let map = text(entry.get("configMapRef")?, "name")?;
    Some((
        text(entry, "prefix").unwrap_or_default().to_string(),
        map.to_string(),
    ))
}

// ponytail: generator `envs:` and `files:` sources are not read; add when a project uses them.
fn kustomization(path: &Path, doc: &Value) -> Kustomization {
    let dir = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let paths = |keys: &[&str]| -> Vec<PathBuf> {
        keys.iter()
            .flat_map(|key| list(doc, key))
            .filter_map(|item| item.as_str().or_else(|| text(item, "path")))
            .map(|p| join(&dir, p))
            .collect()
    };
    let literals = list(doc, "configMapGenerator")
        .iter()
        .filter_map(|g| Some((text(g, "name")?, list(g, "literals"))))
        .flat_map(|(map, literals)| {
            literals.iter().filter_map(move |l| {
                let (key, value) = l.as_str()?.split_once('=')?;
                Some((
                    map.to_string(),
                    key.to_string(),
                    statix::strings::strip_quotes(value),
                ))
            })
        })
        .collect();
    Kustomization {
        includes: paths(&["resources", "bases", "components"]),
        patches: paths(&["patches", "patchesStrategicMerge"]),
        literals,
        dir,
    }
}

/// `dir/path` with `.` and `..` taken out.
fn join(dir: &Path, path: &str) -> PathBuf {
    let mut out = dir.to_path_buf();
    for part in Path::new(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if out.file_name().is_some() => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_sequence)
        .map_or(&[], Vec::as_slice)
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
