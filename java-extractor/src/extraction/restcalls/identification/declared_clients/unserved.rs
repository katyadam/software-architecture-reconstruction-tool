//! Client interfaces that no class implements: their mappings are no endpoints.

use std::collections::BTreeSet;

use models::ir::project::TypedFileRecord;

use super::feign_calls::parents;
use crate::extraction::type_imports::TypeIndex;

/// Leaves out the endpoints of each MicroProfile client. One that a class implements, outside of
/// tests, can be the contract of a service in the project.
pub(crate) fn drop_endpoints(files: &mut [TypedFileRecord], unserved: &BTreeSet<Interface>) {
    for file in files.iter_mut().filter(|_| !unserved.is_empty()) {
        let path = &file.file_path;
        file.endpoints.retain(|e| {
            let declaring = e.declaring_type.clone().unwrap_or_default();
            !unserved.contains(&(path.clone(), declaring))
        });
    }
}

/// File and dotted path.
type Interface = (String, String);

/// The MicroProfile clients that no class of the project implements.
pub(crate) fn unserved(files: &[&TypedFileRecord], index: &TypeIndex) -> BTreeSet<Interface> {
    let mut clients = BTreeSet::new();
    for file in files {
        let interfaces = &file.declared_types.mapped_interfaces;
        let registered = interfaces.iter().filter(|(_, i)| i.config_key.is_some());
        clients.extend(registered.map(|(path, _)| (file.file_path.clone(), path.clone())));
    }
    if clients.is_empty() {
        return clients;
    }
    let running = files
        .iter()
        .filter(|f| !f.language.is_test_path(&f.file_path));
    let classes = running.flat_map(|file| {
        let types = &file.declared_types;
        let types = types
            .supertypes
            .keys()
            .filter(|path| !types.mapped_interfaces.contains_key(*path));
        types.map(|path| (*file, path.as_str()))
    });
    let mut pending: Vec<_> = classes.collect();
    let mut seen = BTreeSet::new();
    while let Some(class) = pending.pop() {
        if seen.insert((class.0.file_path.as_str(), class.1)) {
            clients.remove(&(class.0.file_path.clone(), class.1.to_string()));
            pending.extend(parents(class, index));
        }
    }
    clients
}
