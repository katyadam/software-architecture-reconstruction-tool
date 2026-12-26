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
    /// Functions and types that the project itself declares, with their directories.
    declared: HashMap<&'a str, HashSet<PathBuf>>,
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
        let mut declared = HashMap::<_, HashSet<PathBuf>>::new();
        for file in go() {
            let functions = file.callables.iter().map(|c| c.metadata.name.as_str());
            let types = file.declared_types.mentioned.iter().map(String::as_str);
            for name in functions.chain(types) {
                let dirs = declared.entry(name).or_default();
                dirs.insert(package_path(&file.file_path).into());
            }
        }
        Self {
            packages: Packages::new(&go().collect::<Vec<_>>(), project, read),
            generated,
            protos,
            used: proven_services(files),
            declared,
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
        // Without a directory, any package that can be the imported one counts.
        let last = import.and_then(|import| import.rsplit('/').next());
        let is_package = |own: &Path| match &dir {
            Some(dir) => own == dir,
            None => own.file_name().and_then(|name| name.to_str()) == last,
        };
        let constructor = format!("New{service}Client");
        let mut own = [generated, &constructor]
            .into_iter()
            .filter_map(|name| self.declared.get(name));
        if own.any(|dirs| dirs.iter().any(|dir| is_package(dir))) {
            return None;
        }
        let of_directory = dir.as_ref();
        let of_directory = of_directory.and_then(|dir| self.defined_in(dir, service, path));
        let of_import = || {
            let protos = self.protos.get(import?)?;
            full_name(service, path, protos.iter().copied()).map(str::to_string)
        };
        // The generated files of a vendored package are known, so it needs no guess.
        let is_vendored = dir.is_some()
            && dir == import.and_then(|import| self.packages.vendored_dir(import, path));
        let is_used = !is_vendored && self.used.contains(service);
        let is_used = || is_used.then(|| service.to_string());
        of_directory.or_else(of_import).or_else(is_used)
    }

    fn defined_in(&self, dir: &Path, service: &str, path: &str) -> Option<String> {
        let services = self.generated.get(dir.to_string_lossy().as_ref())?;
        full_name(service, path, services.iter().copied()).map(str::to_string)
    }
}
