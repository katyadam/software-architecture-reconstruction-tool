//! Host names of the configured services, from the configuration and from compose files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use models::configuration::ServiceDescription;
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

/// Index of the service that is built from the directory `dir`. A folder in it can hold a helper,
/// and if another service lies there, either can be built.
fn built_from(dir: &str, services: &[ServiceDescription], deployed: &Deployment) -> Option<usize> {
    let at = deployed.service_of(&format!("{dir}/"))?;
    let base = |s: &ServiceDescription| s.base_dir_path.trim_start_matches(['.', '/']).to_string();
    let own = base(&services[at]);
    let inside = services
        .iter()
        .filter(|s| Path::new(&base(s)).starts_with(&own));
    (inside.count() == 1 && deployed.service_dir(dir) == Some(dir)).then_some(at)
}

/// Host name -> the one service it stands for. A name that others have too is left out.
pub(crate) fn owners(
    blocks: &[Block],
    services: &[ServiceDescription],
    deployed: &Deployment,
) -> BTreeMap<String, String> {
    let keys = ServiceKeys::of(services);
    let mut owners: BTreeMap<String, BTreeSet<Option<&String>>> = BTreeMap::new();
    let mut claim = |name: String, at: Option<usize>| {
        let owner = at.map(|at| &services[at].name);
        owners.entry(name).or_default().insert(owner);
    };
    for block in blocks {
        let context = block.context.as_deref();
        let built = context.and_then(|dir| built_from(dir, services, deployed));
        let named = sole_owner(block.names.iter(), &keys);
        // Two answers are none.
        let owner = built
            .or(named)
            .filter(|at| named.is_none_or(|named| named == *at));
        // The key of an unknown one can be a known service that another file or `services` tells.
        let is_unknown = built.or(named).is_none();
        let names = block.names.iter().skip(usize::from(is_unknown));
        names.for_each(|name| claim(name.clone(), owner));
    }
    for (at, service) in services.iter().enumerate() {
        // `services/beta` is `beta`.
        let name = service.name.rsplit('/').next().unwrap_or_default();
        claim(normalized(name), Some(at));
    }
    let sole = owners.into_iter().filter(|(_, owners)| owners.len() == 1);
    sole.filter_map(|(name, mut owners)| Some((name, owners.pop_first()??.clone())))
        .collect()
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
        let hosts = deployment.hosts.iter();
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
            "shop>shop",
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
        assert!(compose("  stock: {build: ./b/keycloak}").is_empty());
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
        // Something else with that key.
        let edge = ("dev/compose.yml", "  stock: {image: i, hostname: edge}");
        assert_eq!(hosts(TWO, &[built, edge]).len(), 3);
    }

    #[test]
    fn unknown_compose_service_keeps_the_configured_name() {
        let twice = [("beta", "b1", ""), ("beta", "b2", ""), ("x/gamma", "g", "")];
        let text = "  beta: {image: i}\n  gamma: {build: .}";
        let names = hosts(&twice, &[("compose.yml", text)]);
        assert_eq!(names, ["beta>beta", "gamma>x/gamma"]);
    }
}
