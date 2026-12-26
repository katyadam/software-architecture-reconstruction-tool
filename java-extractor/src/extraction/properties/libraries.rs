//! Properties that a library gets from the services that use it.

use std::collections::{BTreeMap, BTreeSet};

use models::placeholders::{OPEN, Properties};

use super::{APPLICATION_PREFIX, ModuleProperties, file_name};

/// Keys that say what a service is, not what the code of a library reads.
const FRAMEWORK: &[&str] = &["spring.", "server.", "management."];

/// Start of the files that a service has. A library can have one for a profile.
const OWN: &[&str] = &["application.", "bootstrap."];

/// For each library the values that all services using it agree on. A key on which they differ
/// refers to itself, so that it has no value and no default counts.
pub(super) fn from_services(modules: &[ModuleProperties]) -> Vec<Properties> {
    let is_service = |m: &ModuleProperties| {
        let is_general = |f: &String| file_name(f).starts_with(APPLICATION_PREFIX);
        // The config server serves the general file to libraries too.
        let is_own = |f: &String| OWN.iter().any(|own| file_name(f).starts_with(own));
        m.files.iter().any(is_own) || !m.shared.iter().all(is_general)
    };
    let added = modules.iter().enumerate().map(|(i, library)| {
        let mut found: BTreeMap<&String, BTreeSet<Option<&String>>> = BTreeMap::new();
        if is_service(library) {
            return Properties::new();
        }
        let services = modules
            .iter()
            .filter(|m| m.uses.contains(&i) && is_service(m));
        let services: Vec<_> = services.map(|m| &m.properties).collect();
        let is_read = |key: &&String| {
            !library.properties.contains_key(*key) && !FRAMEWORK.iter().any(|f| key.starts_with(f))
        };
        for key in services.iter().flat_map(|s| s.keys()).filter(is_read) {
            found
                .entry(key)
                .or_insert_with(|| services.iter().map(|s| s.get(key)).collect());
        }
        let value = |(key, values): (&String, BTreeSet<Option<&String>>)| {
            let agreed = values
                .first()
                .copied()
                .flatten()
                .filter(|_| values.len() == 1);
            let value = agreed.map_or_else(|| format!("{OPEN}{key}}}"), String::clone);
            (key.clone(), value)
        };
        found.into_iter().map(value).collect()
    });
    added.collect()
}
