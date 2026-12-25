//! Compose services that the project only pulls: products of others.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use models::configuration::ServiceDescription;
use serde_yaml::Value;

use crate::discovery::{DEFAULT_MAX_DEPTH, discover};
use crate::kubernetes::owner::ServiceKeys;
use crate::parsers::SourceKind;

/// Hosts of the compose services under `root` that are no service of the project: pulled in a
/// file that builds others, built in no file, and with no name that one of `services` can have.
pub fn pulled_hosts(root: &Path, services: &[ServiceDescription]) -> Vec<String> {
    let files = discover(root, &[SourceKind::DockerCompose], DEFAULT_MAX_DEPTH);
    let texts = files
        .iter()
        .filter_map(|file| std::fs::read_to_string(&file.path).ok());
    hosts_in(texts, services)
}

fn hosts_in(texts: impl Iterator<Item = String>, services: &[ServiceDescription]) -> Vec<String> {
    let mut built = BTreeSet::new();
    let mut beside_built = BTreeSet::new();
    let mut images: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for text in texts {
        let (builds, pulls) = services_of(&text);
        if !builds.is_empty() {
            beside_built.extend(pulls.iter().map(|(name, _)| name.clone()));
        }
        built.extend(builds);
        for (name, image) in pulls {
            images.entry(name).or_default().push(image);
        }
    }
    let own: Vec<String> = services.iter().flat_map(ServiceKeys::names_of).collect();
    let is_own = |name: &str| own.iter().any(|own| can_be(name, own));
    beside_built
        .into_iter()
        .filter(|name| !built.contains(name) && !is_own(name))
        .filter(|name| {
            !images[name]
                .iter()
                .any(|i| is_open(i) || is_own(product(i)))
        })
        .collect()
}

/// The names of the services with `build`, and the others with their images.
fn services_of(compose: &str) -> (Vec<String>, Vec<(String, String)>) {
    let mut doc: Value = serde_yaml::from_str(compose).unwrap_or_default();
    // Else a file with a broken `<<` is read without it.
    let _ = doc.apply_merge();
    let (mut builds, mut pulls) = (Vec::new(), Vec::new());
    let services = doc.get("services").and_then(Value::as_mapping);
    for (name, service) in services.into_iter().flatten() {
        let Some(name) = name.as_str().map(str::to_ascii_lowercase) else {
            continue;
        };
        if service.get("build").is_some() {
            builds.push(name);
        } else if let Some(image) = service.get("image").and_then(Value::as_str) {
            pulls.push((name, image.to_string()));
        }
    }
    (builds, pulls)
}

/// `registry:5000/x/users:1.0@sha256:ab` -> `users`.
fn product(image: &str) -> &str {
    let name = image.rsplit('/').next().unwrap_or(image);
    name.split([':', '@']).next().unwrap_or(name)
}

/// Whether a variable hides which product `image` is.
fn is_open(image: &str) -> bool {
    product(image).contains('$')
}

/// Whether one name is the other, or is it with more words around: `ts-user-service` and `user`.
fn can_be(a: &str, b: &str) -> bool {
    has_words(a, b) || has_words(b, a)
}

fn has_words(name: &str, part: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        let words = text.split(|c: char| !c.is_alphanumeric());
        let words = words.filter(|word| !word.is_empty());
        words.map(str::to_lowercase).collect()
    };
    let (name, part) = (words(name), words(part).concat());
    let runs = (0..name.len()).flat_map(|at| (at + 1..=name.len()).map(move |end| at..end));
    runs.into_iter().any(|run| name[run].concat() == part)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILT: &str = "  web: {build: .}\n";

    fn hosts(files: &[&str]) -> Vec<String> {
        let service = |name: &str, dir: &str, url: &str| ServiceDescription {
            java_analysis: None,
            name: name.into(),
            base_dir_path: dir.into(),
            urls: vec![url.into()],
        };
        let services = [
            service("user", "../p/user", ""),
            service("b", "../p/OrderService", "http://billing.shop:80"),
        ];
        let texts = files.iter().map(|file| format!("services:\n{file}"));
        hosts_in(texts, &services)
    }

    #[test]
    fn pulled_beside_a_built_one() {
        let store = "  Store: {image: 'r.io:5000/x/store:1@sha256:ab'}\n";
        assert_eq!(hosts(&[&format!("{BUILT}{store}")]), ["store"]);
        assert!(hosts(&[store]).is_empty());
        assert!(hosts(&[BUILT, store]).is_empty());
        let built = "  store: {build: ./s, image: x}\n";
        assert!(hosts(&[&format!("{BUILT}{store}"), built]).is_empty());
        let merged = "  web: &w {build: .}\n  store: {<<: *w, image: x}\n";
        assert!(hosts(&[merged]).is_empty());
        assert!(hosts(&["  - broken", ": ["]).is_empty());
    }

    #[test]
    fn names_that_a_configured_service_can_have() {
        for (name, image) in [
            ("ts-user-service", "x/y"),
            ("a1", "todo/user-service:2"),
            ("orders", "x/order_service"),
            ("order-service", "x"),
            ("billing", "x"),
            ("a1", "${IMAGE}"),
            ("a1", "x/y-${KIND}"),
        ] {
            let file = format!("{BUILT}  {name}: {{image: '{image}'}}\n");
            assert!(hosts(&[&file]).is_empty(), "{name} {image}");
        }
        for (name, image) in [("superuser", "x"), ("a1", "${REGISTRY}/y:${TAG}")] {
            let file = format!("{BUILT}  {name}: {{image: '{image}'}}\n");
            assert_eq!(hosts(&[&file]), [name], "{image}");
        }
    }
}
