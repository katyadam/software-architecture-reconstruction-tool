//! Host names of the configured services, from the configuration and from compose files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use models::configuration::ServiceDescription;
use models::interaction_kind::host_of;
use serde_yaml::Value;

use crate::kubernetes::Deployment;
use crate::kubernetes::owner::normalized;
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

/// The service that is built from the directory `dir`. A folder in it can hold a helper, and if
/// another service lies there, either can be built.
fn built_from<'s>(
    dir: &str,
    services: &'s [ServiceDescription],
    deployed: &Deployment,
) -> Option<&'s ServiceDescription> {
    let found = &services[deployed.service_of(&format!("{dir}/"))?];
    let base =
        |s: &'s ServiceDescription| Path::new(s.base_dir_path.trim_start_matches(['.', '/']));
    let inside = services.iter().filter(|s| base(s).starts_with(base(found)));
    (inside.count() == 1 && deployed.service_dir(dir) == Some(dir)).then_some(found)
}

/// Host name -> the one service it stands for. A name that others have too is left out.
pub(crate) fn owners(
    blocks: &[Block],
    services: &[ServiceDescription],
    deployed: &Deployment,
) -> BTreeMap<String, String> {
    // `services/beta` is `beta`.
    let last = |s: &ServiceDescription| normalized(s.name.rsplit('/').next().unwrap_or_default());
    let mut owners: BTreeMap<String, BTreeSet<Option<&String>>> = BTreeMap::new();
    for service in services {
        let claims = owners.entry(last(service)).or_default();
        claims.insert(Some(&service.name));
    }
    for block in blocks {
        let context = block.context.as_deref();
        let built = context.and_then(|dir| built_from(dir, services, deployed));
        let named = services.iter().filter(|s| block.names.contains(&last(s)));
        let found: BTreeSet<_> = built
            .into_iter()
            .chain(named)
            .map(|s| Some(&s.name))
            .collect();
        for name in &block.names {
            let claims = owners.entry(name.clone()).or_default();
            claims.extend(&found);
            // The key of an unknown one can be a known service that another file tells.
            if found.is_empty() && *name != block.names[0] {
                claims.insert(None);
            }
        }
    }
    // `beta.shop.svc` can be short for a url of another service than `beta`.
    for service in services {
        for url in &service.urls {
            let label = host_of(url).split('.').next().map(normalized);
            if let Some(claims) = label.and_then(|label| owners.get_mut(&label)) {
                claims.insert(Some(&service.name));
            }
        }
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
        assert_eq!(names, ["web>web", "worker>worker"]);
        assert!(compose("  stock: {build: ./b/keycloak}").is_empty());
        // The name of a directory is no name of its service.
        assert!(compose("  b: {build: {context: ., dockerfile: g/Dockerfile}}").is_empty());
    }

    #[test]
    fn name_in_a_url_of_another_service() {
        let url = "http://beta.shop.svc.cluster.local";
        let names = hosts(&[("beta", "b", ""), ("shop-beta", "g", url)], &[]);
        assert_eq!(names, ["shop-beta>shop-beta"]);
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
        assert!(has("  stock: {image: i, container_name: stock}"));
        // Something else with that key.
        let edge = ("dev/compose.yml", "  stock: {image: i, hostname: edge}");
        assert_eq!(hosts(TWO, &[built, edge]).len(), 3);
    }

    #[test]
    fn unknown_compose_service_keeps_the_configured_name() {
        let twice = [("beta", "b1", ""), ("beta", "b2", ""), ("x/gamma", "g", "")];
        let text = "  beta: {image: i}\n  gamma: {build: ., container_name: gamma}";
        let names = hosts(&twice, &[("compose.yml", text)]);
        assert_eq!(names, ["beta>beta", "gamma>x/gamma"]);
    }
}
