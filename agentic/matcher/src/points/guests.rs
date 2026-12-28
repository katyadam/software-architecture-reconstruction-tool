//! Code in the folder of one service, its home, that runs in another one, its guest: `omega`
//! imports the client of `alpha` and gives it an address.

use std::collections::{BTreeSet, HashMap};

use agentic_models::ServiceId;
use models::configuration::assign_service;
use models::interaction_kind::host_of;
use models::ir::origins::{Files, Site};

use super::{Owners, shared::has_own_value, shared::is_done, shared::reaches};

/// Who runs a result beside its home, or instead of it.
pub(super) struct Guests<'o> {
    home: &'o str,
    names: BTreeSet<&'o str>,
    /// Nothing in the home runs it.
    is_moved: bool,
}

/// `ids`, the services of the file of the element `at`, with its guests if its address is known.
pub(super) fn join(
    guests: &HashMap<usize, Guests>,
    (at, mut ids): (usize, Vec<ServiceId>),
    is_known: impl Fn() -> bool,
) -> Vec<ServiceId> {
    // A message can count for the file of a caller.
    let is_at_home = |guests: &&Guests| ids.iter().any(|id| id.0 == guests.home) && is_known();
    if let Some(guests) = guests.get(&at).filter(is_at_home) {
        ids.retain(|id| !guests.is_moved || id.0 != guests.home);
        ids.extend(guests.names.iter().map(|name| ServiceId(name.to_string())));
    }
    ids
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
        let is_unused = !owners.attribution.imports(home, &site.file)
            && !known.any(|origin| !origin.files.is_empty() && is_run(&origin.files));
        let mut called = BTreeSet::new();
        for (at, origins) in site.results.iter().enumerate() {
            let given = origins.iter().filter(|origin| origin.is_given);
            let mut names: BTreeSet<_> = given
                .filter_map(|origin| guest(&origin.files, (home, &site.file), owners))
                .collect();
            if names.is_empty() {
                continue;
            }
            let is_moved = !origins.iter().any(|origin| is_run(&origin.files))
                && (is_unused || has_own_value(&site.results[site.passed..], home, owners));
            // As for shared code: callers tell what the function does for a service.
            let is_passed = at < site.passed;
            if is_passed {
                called.extend(names.iter().copied());
            }
            names.retain(|n| (is_passed || !called.contains(n)) && !is_done(site, n, owners));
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

/// The service that runs `file` of `home` with what `files` give: all of them that a service has are
/// its own, and `home` does not run them.
fn guest<'o>(files: &Files, (home, file): (&str, &str), owners: &Owners<'o>) -> Option<&'o str> {
    let makers = files.iter();
    let mut makers = makers.filter_map(|path| assign_service(path, owners.services));
    let guest = makers.next()?.name.as_str();
    let is_guest = makers.all(|maker| maker.name == guest)
        && reaches(files, guest, owners)
        && owners.attribution.reaches(guest, file, owners.services)
        && !reaches(files, home, owners);
    is_guest.then_some(guest)
}
