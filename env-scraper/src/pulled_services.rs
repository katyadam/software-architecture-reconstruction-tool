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
    let texts: Result<Vec<_>, _> = files
        .iter()
        .map(|file| std::fs::read_to_string(&file.path))
        .collect();
    let hosts = texts.ok().and_then(|texts| hosts_in(&texts, services));
    // A file that is not known can have the `build`.
    hosts.unwrap_or_default()
}

fn hosts_in(texts: &[String], services: &[ServiceDescription]) -> Option<Vec<String>> {
    let mut built = BTreeSet::new();
    let mut beside_built = BTreeSet::new();
    let mut images: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for text in texts {
        let (builds, pulls) = services_of(text)?;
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
    let is_pulled = |name: &String| {
        let has_own_image = images[name]
            .iter()
            .any(|i| is_open(i) || is_own(product(i)));
        !built.contains(name) && !is_own(name) && !has_own_image
    };
    Some(beside_built.into_iter().filter(is_pulled).collect())
}

/// Name and image.
type Pulled = (String, String);

/// The names of the services with `build`, and the others with their images. `None`: no YAML.
fn services_of(compose: &str) -> Option<(Vec<String>, Vec<Pulled>)> {
    let mut doc: Value = serde_yaml::from_str(compose).ok()?;
    doc.apply_merge().ok()?;
    let (mut builds, mut pulls) = (Vec::new(), Vec::new());
    // The first version had no `services`.
    let services = doc.get("services").unwrap_or(&doc).as_mapping();
    for (name, service) in services.into_iter().flatten() {
        let Some(name) = name.as_str().map(str::to_ascii_lowercase) else {
            continue;
        };
        // Its `build` can be in the service that it extends.
        let is_open = service.get("extends").or(service.get("<<")).is_some();
        if service.get("build").is_some() {
            builds.push(name);
        } else if let Some(image) = service.get("image").and_then(Value::as_str) {
            let image = if is_open { "$" } else { image };
            pulls.push((name, image.to_string()));
        }
    }
    Some((builds, pulls))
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
    let (name, part) = (words(name), words(part).concat());
    let runs = (0..name.len()).flat_map(|at| (at + 1..=name.len()).map(move |end| at..end));
    runs.into_iter().any(|run| name[run].concat() == part)
}

/// `Orders`, `order` and `orderservice` are one word.
fn words(name: &str) -> Vec<String> {
    let name = name.to_lowercase();
    let words = name.split(|c: char| !c.is_alphanumeric());
    let words = words.map(|word| match word.strip_suffix("service") {
        Some(start) if !start.is_empty() => start,
        _ => word,
    });
    let words = words.map(|word| word.trim_end_matches('s'));
    let words = words.filter(|word| !word.is_empty());
    words.map(str::to_string).collect()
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
        let texts: Vec<_> = files.iter().map(|f| format!("services:\n{f}")).collect();
        hosts_in(&texts, &services).unwrap_or_default()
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
        let anchors = "  a: &a {build: .}\n  b: &b {<<: *a}\n  store: {<<: *b, image: x}\n";
        assert!(hosts(&[anchors]).is_empty());
        let extends = "  store: {extends: {service: a}, image: x}\n";
        assert!(hosts(&[&format!("{BUILT}{extends}")]).is_empty());
        // The broken file can have the `build`.
        assert!(hosts(&[&format!("{BUILT}{store}"), ": ["]).is_empty());
        let first_version = "web: {build: .}\nstore: {image: x}\n".to_string();
        assert_eq!(hosts_in(&[first_version], &[]), Some(vec!["store".into()]));
    }

    #[test]
    fn names_that_a_configured_service_can_have() {
        for (name, image) in [
            ("ts-user-service", "x/y"),
            ("a1", "todo/user-service:2"),
            ("orders", "x/order_service"),
            ("order-service", "x"),
            ("billing", "x"),
            ("users", "x"),
            ("userservice", "x"),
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
