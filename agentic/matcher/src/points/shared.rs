//! Values in shared code that other services gave it.

use std::collections::HashSet;

use models::configuration::assign_service;
use models::ir::origins::{Origin, Site};

use super::Owners;

/// The results of `sites`, by index, that do not count for a service: the values are those of
/// others.
pub(super) fn foreign<'o>(sites: &[Site], owners: &Owners<'o>) -> HashSet<(usize, &'o str)> {
    let mut foreign = HashSet::new();
    for site in sites {
        // The code of one service runs there, whoever gives the value.
        if assign_service(&site.file, owners.services).is_some() {
            continue;
        }
        for service in owners.attribution.services_of(&site.file, owners.services) {
            let name = service.name.as_str();
            if !has_own_value(site, name, owners) {
                continue;
            }
            for (at, origins) in site.results.iter().enumerate() {
                let counts = |o: &Origin| o.files.is_empty() || is_own(o, name, owners);
                if !origins.iter().any(counts) {
                    foreign.insert((site.first + at, name));
                }
            }
        }
    }
    foreign
}

/// Is it known what `service` gives the code? Otherwise any value can be the one it uses. A known
/// object in shared code says nothing if the service also makes one that is not known.
fn has_own_value(site: &Site, service: &str, owners: &Owners) -> bool {
    let own = site.results.iter().flatten();
    let own = own.filter(|o| !o.files.is_empty() && is_own(o, service, owners));
    let (known, unknown): (Vec<_>, Vec<_>) = own.partition(|o| o.is_known);
    let is_of_service = |file: &String| {
        assign_service(file, owners.services).is_some_and(|owner| owner.name == service)
    };
    !known.is_empty()
        && (unknown.is_empty() || known.iter().any(|o| o.files.iter().any(is_of_service)))
}

fn is_own(origin: &Origin, service: &str, owners: &Owners) -> bool {
    let reaches = |file: &String| {
        let services = owners.services;
        owners.attribution.reaches(service, file, services)
    };
    origin.files.iter().all(reaches)
}
