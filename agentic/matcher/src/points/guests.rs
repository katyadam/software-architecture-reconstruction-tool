//! Code in the folder of one service, its home, that runs in another one, its guest: `omega`
//! imports the client of `alpha` and gives it an address.

use std::collections::{BTreeSet, HashMap};

use agentic_models::ServiceId;
use models::configuration::assign_service;
use models::interaction_kind::host_of;
use models::ir::origins::{Files, Site};

use super::{Owners, shared::has_own_value, shared::reaches};

/// Who runs a result beside its home, or instead of it.
pub(super) struct Guests<'o> {
    home: &'o str,
    names: BTreeSet<&'o str>,
    /// Nothing in the home runs it.
    is_moved: bool,
}

impl Guests<'_> {
    /// `ids`, the services of the file of the element, with the guests.
    fn join(&self, mut ids: Vec<ServiceId>) -> Vec<ServiceId> {
        // A message can count for the file of a caller.
        if !ids.iter().any(|id| id.0 == self.home) {
            return ids;
        }
        ids.retain(|id| !self.is_moved || id.0 != self.home);
        ids.extend(self.names.iter().map(|name| ServiceId(name.to_string())));
        ids
    }
}

/// `ids`, the services of the file of the element `at`, with its guests if its address is known.
pub(super) fn join(
    guests: &HashMap<usize, Guests>,
    (at, ids): (usize, Vec<ServiceId>),
    is_known: impl Fn() -> bool,
) -> Vec<ServiceId> {
    match guests.get(&at).filter(|_| is_known()) {
        Some(guests) => guests.join(ids),
        None => ids,
    }
}

pub(super) fn has_known_host(target: &str) -> bool {
    let host = host_of(target);
    !host.is_empty() && !host.contains(['{', '}'])
}

/// The guests of the results of `sites`, by index.
pub(super) fn guests<'o>(sites: &[Site], owners: &Owners<'o>) -> HashMap<usize, Guests<'o>> {
    let mut found = HashMap::new();
    for site in sites {
        let Some(home) = assign_service(&site.file, owners.services) else {
            continue;
        };
        let home = home.name.as_str();
        let is_run = |files: &Files| files.is_empty() || reaches(files, home, owners);
        let mut known = site.results.iter().flatten();
        let is_unused = !owners.attribution.is_used_at_home(&site.file)
            && !known.any(|origin| !origin.files.is_empty() && is_run(&origin.files));
        for (at, origins) in site.results.iter().enumerate() {
            let given = origins.iter().filter(|origin| origin.is_given);
            let names: BTreeSet<_> = given
                .filter_map(|origin| guest(&origin.files, (home, &site.file), owners))
                .collect();
            if names.is_empty() {
                continue;
            }
            let is_moved = !origins.iter().any(|origin| is_run(&origin.files))
                && (is_unused || has_own_value(&site.results[site.passed..], home, owners));
            let guests = Guests {
                home,
                names,
                is_moved,
            };
            found.insert(site.first + at, guests);
        }
    }
    found
}

/// The one service that runs `file` of `home` with what `files` give: no file of another service
/// is among them, and `home` does not run them all.
fn guest<'o>(files: &Files, (home, file): (&str, &str), owners: &Owners<'o>) -> Option<&'o str> {
    if files.is_empty() || reaches(files, home, owners) {
        return None;
    }
    let services = owners.services;
    let makers = files.iter().filter_map(|f| assign_service(f, services));
    let makers: BTreeSet<_> = makers.map(|service| service.name.as_str()).collect();
    let is_guest = |name: &&str| {
        makers.iter().all(|maker| maker == name)
            && reaches(files, name, owners)
            && owners.attribution.reaches(name, file, services)
    };
    let names = services.iter().map(|service| service.name.as_str());
    let guests: BTreeSet<_> = names.filter(is_guest).collect();
    match guests.len() {
        1 => guests.into_iter().next(),
        _ => None,
    }
}
