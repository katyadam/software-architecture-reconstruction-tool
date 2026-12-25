//! Compose services that the project only pulls: products of others.

use std::collections::BTreeSet;
use std::path::Path;

use models::configuration::ServiceDescription;
use serde_yaml::Value;

use crate::discovery::{DEFAULT_MAX_DEPTH, discover};
use crate::kubernetes::owner::ServiceKeys;
use crate::parsers::SourceKind;

/// A service of one compose file.
struct Service {
    name: String,
    image: Option<String>,
    is_built: bool,
    /// Its `build` can be in the service that it extends, or a variable hides its image.
    is_open: bool,
    /// It gets files of the project, which can be its routes.
    has_files: bool,
    /// Services that it can name: words of the settings that hold an address.
    named: Vec<String>,
}

/// Hosts of the compose services under `root` that are no service of the project: pulled in a
/// file that builds others, built in no file, with no name that one of `services` can have, and
/// not set up to reach a service of the project, like a gateway.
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

fn hosts_in(texts: &[String], configured: &[ServiceDescription]) -> Option<Vec<String>> {
    let files: Option<Vec<_>> = texts.iter().map(|text| services_of(text)).collect();
    let files = files?;
    let all = || files.iter().flatten();
    let built: BTreeSet<&str> = all().filter(|s| s.is_built).map(|s| &*s.name).collect();
    let own: Vec<String> = configured.iter().flat_map(ServiceKeys::names_of).collect();
    let can_be_own = |name: &str| own.iter().any(|own| can_be(name, own));
    let is_own = |s: &Service| {
        let can_have_image = |image: &String| can_be_own(product(image));
        s.is_open
            || built.contains(&*s.name)
            || can_be_own(&s.name)
            || s.image.as_ref().is_some_and(can_have_image)
    };
    let own_names: BTreeSet<&str> = all().filter(|s| is_own(s)).map(|s| &*s.name).collect();
    let is_ours = |s: &Service| {
        s.has_files
            || own_names.contains(&*s.name)
            || s.named.iter().any(|name| own_names.contains(&**name))
    };
    let ours: BTreeSet<&str> = all().filter(|s| is_ours(s)).map(|s| &*s.name).collect();
    let pulled: BTreeSet<&str> = files
        .iter()
        .filter(|file| file.iter().any(|s| s.is_built))
        .flatten()
        .filter(|s| s.image.is_some() && !ours.contains(&*s.name))
        .map(|s| &*s.name)
        .collect();
    Some(pulled.into_iter().map(str::to_string).collect())
}

/// `None`: no YAML.
fn services_of(compose: &str) -> Option<Vec<Service>> {
    let mut doc: Value = serde_yaml::from_str(compose).ok()?;
    doc.apply_merge().ok()?;
    // The first version had no `services`.
    let services = doc.get("services").unwrap_or(&doc).as_mapping();
    let services = services.into_iter().flatten().filter_map(|(name, s)| {
        let image = s.get("image").and_then(Value::as_str);
        Some(Service {
            name: name.as_str()?.to_ascii_lowercase(),
            image: image.map(str::to_string),
            is_built: s.get("build").is_some(),
            is_open: s.get("extends").or(s.get("<<")).is_some()
                || image.is_some_and(|image| product(image).contains('$')),
            has_files: has_files(s),
            named: named(s),
        })
    });
    Some(services.collect())
}

/// Whether `service` has `configs` or a volume that is a path and no name.
fn has_files(service: &Value) -> bool {
    let is_bind = |volume: &Value| match volume.as_str() {
        Some(volume) => volume.contains(':') && volume.starts_with(['.', '/', '~', '$']),
        None => volume.get("type").and_then(Value::as_str) == Some("bind"),
    };
    let volumes = service.get("volumes").and_then(Value::as_sequence);
    service.get("configs").is_some() || volumes.is_some_and(|all| all.iter().any(is_bind))
}

fn named(service: &Value) -> Vec<String> {
    let keys = ["depends_on", "links", "environment", "command"];
    let mut texts = Vec::new();
    for (key, value) in keys
        .iter()
        .filter_map(|key| Some((*key, service.get(*key)?)))
    {
        // `!override [web]`.
        let value = match value {
            Value::Tagged(tagged) => &tagged.value,
            value => value,
        };
        match value {
            Value::String(text) => texts.push(text.as_str()),
            Value::Sequence(all) if key == "environment" => {
                let values = all
                    .iter()
                    .filter_map(|entry| entry.as_str()?.split_once('='));
                texts.extend(values.map(|(_, value)| value));
            }
            Value::Sequence(all) => texts.extend(all.iter().filter_map(Value::as_str)),
            Value::Mapping(all) if key == "depends_on" => {
                texts.extend(all.keys().filter_map(Value::as_str));
            }
            Value::Mapping(all) => texts.extend(all.values().filter_map(Value::as_str)),
            _ => {}
        }
    }
    let is_end = |c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '.');
    let words = texts.into_iter().flat_map(|text| text.split(is_end));
    // `${HOST:-web}` ends in `-web`.
    let words = words.map(|word| word.trim_matches(['-', '_', '.']));
    words.map(str::to_ascii_lowercase).collect()
}

/// `registry:5000/x/users:1.0@sha256:ab` -> `users`.
fn product(image: &str) -> &str {
    let name = image.rsplit('/').next().unwrap_or(image);
    name.split([':', '@']).next().unwrap_or(name)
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
    fn set_up_to_reach_the_project() {
        for setting in [
            "volumes: ['./n.conf:/etc/n.conf:ro']",
            "volumes: ['${DIR}/n.conf:/etc/n.conf']",
            "volumes: [{type: bind, source: ./a, target: /a}]",
            "configs: [routes]",
            "depends_on: [web]",
            "depends_on: {web: {condition: service_started}}",
            "links: ['web:w']",
            "environment: {UPSTREAM: 'http://web:80/x'}",
            "environment: ['UPSTREAM=Web:80']",
            "command: ['--to', 'http://web']",
            "command: proxy --to web:80",
            // Pulled, but can be the configured `user`.
            "depends_on: [user-service]",
            "depends_on: [a1]",
            "depends_on: [a2]",
            "depends_on: !override [web]",
            "environment: {UPSTREAM: '${HOST:-web}'}",
        ] {
            let user = "  user-service: {image: x}\n  a1: {image: x/user}\n  a2: {image: '${A}'}\n";
            let gate = format!("{BUILT}{user}  gate: {{image: y, {setting}}}\n");
            assert!(hosts(&[&gate]).is_empty(), "{setting}");
            let changed = format!("  gate: {{{setting}}}\n");
            let plain = format!("{BUILT}{user}  gate: {{image: y}}\n");
            assert!(hosts(&[&plain, &changed]).is_empty(), "{setting}");
        }
        for setting in [
            "volumes: ['data:/data', '/data']",
            "volumes: [{type: volume, source: data, target: /a}]",
            "depends_on: [store-db]",
            "environment: {A: web-site, web: x, B: 1}",
            "environment: ['web=x']",
        ] {
            let store =
                format!("{BUILT}  store-db: {{image: x}}\n  store: {{image: y, {setting}}}\n");
            assert_eq!(hosts(&[&store]), ["store", "store-db"], "{setting}");
        }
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
