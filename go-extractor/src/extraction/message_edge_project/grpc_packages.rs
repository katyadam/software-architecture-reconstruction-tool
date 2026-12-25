//! What the project knows about generated gRPC packages: the services they define, with
//! their proto names, and whether a name like `New<S>Client` is generated at all.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use models::ir::{language::Language, language_rules::ProjectFiles, project::TypedFileRecord};
use statix::grpc_services::{Definition, definitions, full_name};

use super::grpc_provenance::proven_services;
use crate::extraction::{module_imports::Packages, shared::package_path};

const GO_PACKAGE: &str = "go_package";

pub(super) struct GrpcPackages<'a> {
    packages: Packages<'a>,
    /// Services of the generated files in a directory.
    generated: HashMap<String, Vec<Definition<'a>>>,
    /// Services by the import path that their `.proto` file sets.
    protos: HashMap<&'a str, Vec<Definition<'a>>>,
    /// Services with a client constructor or a registration in the code.
    used: HashSet<String>,
    /// Directory and name of the functions and types that the project itself declares.
    declared: HashSet<(PathBuf, &'a str)>,
}

impl<'a> GrpcPackages<'a> {
    pub(super) fn new(
        files: &'a [TypedFileRecord],
        project: &'a ProjectFiles,
        read: impl Fn(&Path) -> Option<String>,
    ) -> Self {
        let go = || files.iter().filter(|f| f.language == Language::Go);
        let mut generated = HashMap::<_, Vec<_>>::new();
        let mut protos = HashMap::<_, Vec<_>>::new();
        for definition in definitions(files) {
            let (path, service) = definition;
            if path.ends_with(".go") {
                let services = generated.entry(package_path(path)).or_default();
                services.push(definition);
            } else if let Some(package) = service.language_packages.get(GO_PACKAGE) {
                // `path;name`
                let path = package.split(';').next().unwrap_or(package);
                protos.entry(path).or_default().push(definition);
            }
        }
        let declared = go().flat_map(|file| {
            let functions = file.callables.iter().map(|c| c.metadata.name.as_str());
            let types = file.declared_types.mentioned.iter().map(String::as_str);
            let names = functions.chain(types);
            names.map(|name| (package_path(&file.file_path).into(), name))
        });
        Self {
            packages: Packages::new(&go().collect::<Vec<_>>(), project, read),
            generated,
            protos,
            used: proven_services(files),
            declared: declared.collect(),
        }
    }

    /// The proto name of `service` if `file` can have it from generated code by the name
    /// `generated` in the package `qualifier`; only `service` if its package is not known. A
    /// project often wraps a stub in a client of its own with the same name.
    pub(super) fn service(
        &self,
        qualifier: Option<&str>,
        generated: &str,
        service: &str,
        file: &TypedFileRecord,
    ) -> Option<String> {
        let path = file.file_path.as_str();
        // Path of the import, and the directory of the package if the project has it.
        let (import, dir) = match qualifier {
            None => (None, Path::new(path).parent().map(Path::to_path_buf)),
            Some(qualifier) => {
                let import = file.imports.iter().find(|i| i.codeword == qualifier)?;
                let import = import.orig_module.as_str();
                (Some(import), self.packages.dir_of(import, path))
            }
        };
        let of_directory = dir.as_ref();
        let of_directory = of_directory.and_then(|dir| self.defined_in(dir, service, path));
        let of_import = || {
            let protos = self.protos.get(import?)?;
            full_name(service, path, protos.iter().copied()).map(str::to_string)
        };
        let constructor = format!("New{service}Client");
        let is_own = |name| {
            let dir = dir.clone();
            dir.is_some_and(|dir| self.declared.contains(&(dir, name)))
        };
        let is_generated =
            || self.used.contains(service) && !is_own(generated) && !is_own(&constructor);
        of_directory
            .or_else(of_import)
            .or_else(|| is_generated().then(|| service.to_string()))
    }

    fn defined_in(&self, dir: &Path, service: &str, path: &str) -> Option<String> {
        let services = self.generated.get(dir.to_string_lossy().as_ref())?;
        full_name(service, path, services.iter().copied()).map(str::to_string)
    }
}
