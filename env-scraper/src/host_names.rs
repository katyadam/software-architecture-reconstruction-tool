//! Host names of the configured services, from the configuration and from compose files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use models::configuration::ServiceDescription;
use models::interaction_kind::host_of;
use models::ir::language::Language;
use serde_yaml::Value;

use crate::kubernetes::Deployment;
use crate::kubernetes::owner::{ServiceKeys, normalized, sole_owner};
use crate::parsers::docker_compose::build_context;

/// A service of a compose file: its key first, then its other names on the network.
#[derive(Debug)]
pub(crate) struct Block {
    names: Vec<String>,
    context: Option<String>,
}

/// The services of the compose file `path`.
pub(crate) fn blocks(path: &Path, text: &str) -> Vec<Block> {
    let Ok(mut doc) = serde_yaml::from_str::<Value>(text) else {
        return vec![];
    };
    // Without valid merges the blocks still have their own names.
    let _ = doc.apply_merge();
    let services = doc.get("services").and_then(Value::as_mapping);
    let blocks = services.into_iter().flatten().filter_map(|(key, service)| {
        let networks = service.get("networks").and_then(Value::as_mapping);
        let aliases = networks.into_iter().flat_map(|all| all.values());
        let aliases = aliases.filter_map(|n| n.get("aliases")?.as_sequence());
        let names = ["container_name", "hostname"].map(|name| service.get(name));
        let names = names.into_iter().flatten().chain(aliases.flatten());
        let names = names.filter_map(Value::as_str).filter(|n| !n.contains('$'));
        Some(Block {
            names: [key.as_str()?]
                .into_iter()
                .chain(names)
                .map(normalized)
                .collect(),
            context: build_context(service, path),
        })
    });
    blocks.collect()
}

/// Index of the service whose code lies in the build context `dir`. Not if another service lies in
/// that service, as either can be built there, nor for a stand-in among its tests.
fn built_from(
    dir: &str,
    services: &[ServiceDescription],
    deployment: &Deployment,
) -> Option<usize> {
    let dir = format!("{dir}/");
    let at = deployment.service_of(&dir)?;
    let base = |at: usize| Path::new(services[at].base_dir_path.trim_start_matches(['.', '/']));
    let is_shared = (0..services.len()).any(|o| o != at && base(o).starts_with(base(at)));
    (!is_shared && !Language::Unknown.is_test_path(&dir)).then_some(at)
}

/// Host name -> the one service it stands for. A name that several services have, or a compose
/// service that is not configured, is left out, and so is the host of a configured url.
pub(crate) fn owners(
    blocks: &[Block],
    services: &[ServiceDescription],
    deployment: &Deployment,
) -> BTreeMap<String, String> {
    let keys = ServiceKeys::of(services);
    let owner = |block: &Block| {
        let built = block.context.as_deref();
        let built = built.and_then(|dir| built_from(dir, services, deployment));
        let named = sole_owner(block.names.iter(), &keys);
        // Two answers are none.
        let is_clear = built.is_none() || named.is_none() || built == named;
        let at = built.or(named).filter(|_| is_clear)?;
        Some(services[at].name.as_str())
    };
    // Another file can run the same compose service from an image.
    let mut by_key: BTreeMap<&str, BTreeSet<Option<&str>>> = BTreeMap::new();
    for block in blocks {
        by_key
            .entry(&block.names[0])
            .or_default()
            .insert(owner(block));
    }
    for owners in by_key.values_mut().filter(|owners| owners.len() > 1) {
        owners.remove(&None);
    }
    let mut claims: BTreeMap<String, BTreeSet<Option<&str>>> = BTreeMap::new();
    for block in blocks {
        for name in &block.names {
            claims
                .entry(name.clone())
                .or_default()
                .extend(&by_key[block.names[0].as_str()]);
        }
    }
    for service in services {
        // `services/beta` is `beta`.
        let name = service.name.rsplit('/').next().map(normalized);
        claims
            .entry(name.unwrap_or_default())
            .or_default()
            .insert(Some(&service.name));
        for url in &service.urls {
            claims
                .entry(normalized(host_of(url)))
                .or_default()
                .insert(None);
        }
    }
    let sole = claims
        .into_iter()
        .filter(|(name, owners)| owners.len() == 1 && !name.is_empty());
    let sole = sole.filter_map(|(name, mut owners)| Some((name, owners.pop_first()??.to_string())));
    sole.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `name>service` for services in `p/<dir>` and compose files, given as `(path, services)`.
    fn hosts(services: &[(&str, &str, &str)], files: &[(&str, &str)]) -> Vec<String> {
        let service = |(name, dir, url): &(&str, &str, &str)| ServiceDescription {
            name: name.to_string(),
            base_dir_path: format!("p/{dir}"),
            urls: vec![url.to_string()],
            java_analysis: None,
        };
        let services: Vec<_> = services.iter().map(service).collect();
        let root = tempfile::tempdir().expect("directory");
        for (path, text) in files {
            let path = root.path().join("p").join(path);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
            std::fs::write(path, format!("services:\n{text}")).expect("file");
        }
        let deployment = Deployment::read(&root.path().join("p"), &services);
        let hosts = deployment.hosts().iter();
        hosts
            .map(|(name, owner)| format!("{name}>{owner}"))
            .collect()
    }

    const TWO: &[(&str, &str, &str)] = &[("beta", "b", ""), ("gamma", "g", "")];

    fn compose(text: &str) -> Vec<String> {
        let mut names = hosts(TWO, &[("docker-compose.yml", text)]);
        names.retain(|name| !["beta>beta", "gamma>gamma"].contains(&name.as_str()));
        names
    }

    #[test]
    fn configured_names() {
        let names = hosts(
            &[
                ("Beta_Service", "a", ""),
                ("services/gamma", "b", ""),
                ("x/twice", "c", ""),
                ("y/twice", "d", ""),
                ("shop", "e", "http://shop:80"),
                ("web", "f", "http://localhost:80"),
            ],
            &[],
        );
        let expected = [
            "beta-service>Beta_Service",
            "gamma>services/gamma",
            "web>web",
        ];
        assert_eq!(names, expected);
    }

    #[test]
    fn names_of_a_compose_service() {
        let names = "container_name: c, hostname: H, networks: {n: {aliases: [x_1]}, m: null}";
        let expected = ["c>beta", "h>beta", "stock>beta", "x-1>beta"];
        assert_eq!(
            compose(&format!("  stock: {{build: ./b, {names}}}")),
            expected
        );
        assert_eq!(compose("  beta: {image: i, hostname: h}"), ["h>beta"]);
        assert_eq!(compose("  beta: {build: ., hostname: h}"), ["h>beta"]);
        assert!(compose("  beta: {build: ./b, hostname: '${P}h', networks: [n]}").is_empty());
    }

    #[test]
    fn name_of_several_decides_nothing() {
        for (text, name) in [
            (
                "  s: {build: ./b, hostname: h}\n  t: {build: ./g, hostname: h}",
                "h",
            ),
            (
                "  s: {build: ./b, hostname: h}\n  db: {image: i, hostname: h}",
                "h",
            ),
            ("  s: {build: ./b, hostname: gamma}", "s"),
            (
                "  proxy: {image: i, networks: {n: {aliases: [beta, gamma]}}}",
                "beta",
            ),
        ] {
            let names = hosts(TWO, &[("docker-compose.yml", text)]);
            let start = format!("{name}>");
            assert!(!names.iter().any(|n| n.starts_with(&start)), "{text}");
        }
    }

    #[test]
    fn context_that_does_not_tell_the_service() {
        let nested = [("web", ".", ""), ("worker", "w", "")];
        let at_root = "  jobs: {build: {context: ., dockerfile: w/Dockerfile}}\n  w: {build: .}";
        let names = hosts(&nested, &[("compose.yml", at_root)]);
        assert_eq!(names, ["w>worker", "web>web", "worker>worker"]);
        assert!(compose("  stock: {build: ./b/test/mock}").is_empty());
    }

    #[test]
    fn one_compose_service_in_several_files() {
        let built = ("docker-compose.yml", "  stock: {build: ./b}");
        let has = |other: &str| {
            let files = [built, ("dev/compose.yml", other)];
            hosts(TWO, &files).contains(&"stock>beta".to_string())
        };
        assert!(has("  stock: {image: i}"));
        assert!(!has("  stock: {build: ../g}"));
    }
}
