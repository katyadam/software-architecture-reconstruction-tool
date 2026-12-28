//! Values in shared code that other services gave it.

use std::collections::HashSet;

use models::configuration::assign_service;
use models::ir::origins::{Files, Origin, Site};

use super::Owners;

/// The results of `sites`, by index, that do not count for a service: the values are those of
/// others.
pub(super) fn foreign<'o>(sites: &[Site], owners: &Owners<'o>) -> HashSet<(usize, &'o str)> {
    let mut foreign = HashSet::new();
    for site in sites {
        let is_shared = assign_service(&site.file, owners.services).is_none();
        for service in owners.attribution.services_of(&site.file, owners.services) {
            let name = service.name.as_str();
            let counts = |origins: &Vec<Origin>| {
                let mut origins = origins.iter();
                origins.any(|o| o.files.is_empty() || is_own(o, name, owners))
            };
            let (passed, found) = site.results.split_at(site.passed);
            // Of callers, only the own ones run the code for the service. If none is known, the
            // code gives what it does without them.
            let is_called = passed.iter().any(counts);
            let is_done = is_done(site, name, owners);
            // The code of one service runs there, whoever makes the object.
            let is_known = is_shared && has_own_value(found, name, owners);
            let is_foreign = |(at, origins): &(usize, &Vec<Origin>)| {
                is_done
                    || match *at < site.passed {
                        true => !is_called || !counts(origins),
                        false => is_called || is_known && !counts(origins),
                    }
            };
            let results = site.results.iter().enumerate().filter(is_foreign);
            foreign.extend(results.map(|(at, _)| (site.first + at, name)));
        }
    }
    foreign
}

/// Is it the function that the call runs that sends the request for `service`?
pub(super) fn is_done(site: &Site, service: &str, owners: &Owners) -> bool {
    site.done_in.iter().any(|(file, files)| {
        let running = owners.attribution.services_of(file, owners.services);
        running.iter().any(|owner| owner.name == service) && reaches(files, service, owners)
    })
}

/// Is it known what `service` gives the code? Otherwise any value can be the one it uses. A known
/// object in shared code says nothing if the service also makes one that is not known.
pub(super) fn has_own_value(results: &[Vec<Origin>], service: &str, owners: &Owners) -> bool {
    let own = results.iter().flatten();
    let own = own.filter(|o| !o.files.is_empty() && is_own(o, service, owners));
    let (known, unknown): (Vec<_>, Vec<_>) = own.partition(|o| o.is_known);
    let is_of_service = |file: &String| {
        assign_service(file, owners.services).is_some_and(|owner| owner.name == service)
    };
    !known.is_empty()
        && (unknown.is_empty() || known.iter().any(|o| o.files.iter().any(is_of_service)))
}

fn is_own(origin: &Origin, service: &str, owners: &Owners) -> bool {
    reaches(&origin.files, service, owners)
}

/// Does `service` own or import all of `files`?
pub(super) fn reaches(files: &Files, service: &str, owners: &Owners) -> bool {
    let reaches = |file: &String| {
        let services = owners.services;
        owners.attribution.reaches(service, file, services)
    };
    files.iter().all(reaches)
}
