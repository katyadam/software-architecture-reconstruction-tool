//! Values in shared code that other services gave it.

use std::collections::HashSet;

use models::configuration::assign_service;
use models::ir::origins::{Site, Variant};

use super::Owners;

/// The results of `sites`, by index, that do not count for a service: the values are those of
/// others. One without a known value of its own keeps all, as it is not known which it uses.
pub(super) fn foreign<'o>(sites: &[Site], owners: &Owners<'o>) -> HashSet<(usize, &'o str)> {
    let mut foreign = HashSet::new();
    for site in sites {
        // The code of one service runs there, whoever gives the value.
        if assign_service(&site.file, owners.services).is_some() {
            continue;
        }
        for service in owners.attribution.services_of(&site.file, owners.services) {
            let name = service.name.as_str();
            let reaches = |file: &String| {
                let mut of_file = owners
                    .attribution
                    .services_of(file, owners.services)
                    .into_iter();
                of_file.any(|sd| sd.name == name)
            };
            let is_own = |v: &Variant| {
                let mut origins = v.origins.iter().filter(|files| !files.is_empty());
                origins.any(|files| files.iter().all(reaches))
            };
            if !site.variants.iter().any(|v| v.is_known && is_own(v)) {
                continue;
            }
            for (at, variant) in site.variants.iter().enumerate() {
                let is_for_all = variant.origins.iter().any(|files| files.is_empty());
                if !is_for_all && !is_own(variant) {
                    foreign.insert((site.first + at, name));
                }
            }
        }
    }
    foreign
}
