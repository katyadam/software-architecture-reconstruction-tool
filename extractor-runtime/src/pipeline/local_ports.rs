//! Which service a port on the local host means. Language-neutral; the language adapter names the
//! port that a module listens on.

use std::collections::{BTreeMap, BTreeSet};

use java_extractor::extraction::properties::server_port;
use models::configuration::{ServiceDescription, assign_service};
use models::interaction_kind::port_of;
use models::placeholders::PropertyScopes;

/// Port -> the one service that has it, by its configured urls and the settings of its modules.
/// A port that others have too, also modules of no service, is left out.
pub fn owners(
    services: &[ServiceDescription],
    scopes: &PropertyScopes,
) -> BTreeMap<String, String> {
    let mut owners: BTreeMap<String, BTreeSet<Option<&str>>> = BTreeMap::new();
    for service in services {
        for port in service.urls.iter().filter_map(|url| port_of(url)) {
            let claims = owners.entry(port.to_string()).or_default();
            claims.insert(Some(&service.name));
        }
    }
    for (root, properties) in scopes.iter() {
        if let Some(port) = server_port(properties) {
            let service = assign_service(&format!("{root}/"), services);
            let claims = owners.entry(port).or_default();
            claims.insert(service.map(|s| s.name.as_str()));
        }
    }
    let sole = owners.into_iter().filter(|(_, owners)| owners.len() == 1);
    sole.filter_map(|(port, mut owners)| Some((port, owners.pop_first()??.to_string())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use models::placeholders::Properties;

    #[test]
    fn a_port_of_one_service() {
        let service = |name: &str, url: &str| ServiceDescription {
            name: name.into(),
            base_dir_path: name.into(),
            urls: vec![url.into()],
            java_analysis: None,
        };
        let services = [
            service("alpha", "http://alpha:80"),
            service("beta", "http://beta:80"),
            service("gamma", "http://gamma:81"),
        ];
        let mut scopes = PropertyScopes::default();
        for (root, port) in [
            ("p/alpha", "${PORT:8081}"),
            ("p/beta/main", "8082"),
            ("p/gamma", "8083"),
            ("p/tool", "8083"),
            ("p/beta/open", "${PORT}"),
        ] {
            let properties = Properties::from([("server.port".into(), port.into())]);
            scopes.add(root, properties);
        }
        scopes.add("p/gamma/plain", Properties::default());
        let want = [("81", "gamma"), ("8080", "gamma"), ("8081", "alpha")];
        let want = want.into_iter().chain([("8082", "beta")]);
        let want: BTreeMap<_, _> = want.map(|(p, s)| (p.to_string(), s.to_string())).collect();
        assert_eq!(owners(&services, &scopes), want);
    }
}
