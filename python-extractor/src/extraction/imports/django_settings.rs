//! The module that `django.conf.settings` stands for: the one `DJANGO_SETTINGS_MODULE` names.

use std::path::Path;

use models::Import;
use models::ir::language_rules::Deployed;
use models::ir::project::TypedFileRecord;
use statix::strings::unquote;

use crate::extraction::module_imports::Modules;

const VARIABLE: &str = "DJANGO_SETTINGS_MODULE";

pub(super) struct DjangoSettings<'m, 'a> {
    modules: &'m Modules<'a>,
    deployed: &'m Deployed<'m>,
    /// What `manage.py`, `wsgi.py` and others set: the directory of the project, and its
    /// settings if they are known.
    projects: Vec<(&'a Path, Option<&'a TypedFileRecord>)>,
}

impl<'m, 'a> DjangoSettings<'m, 'a> {
    pub fn new(
        files: &[&'a TypedFileRecord],
        modules: &'m Modules<'a>,
        deployed: &'m Deployed<'m>,
    ) -> Self {
        let set = |file: &&'a TypedFileRecord| {
            let file: &'a TypedFileRecord = file;
            let calls = file.call_statements.iter();
            let set = calls.filter_map(|call| {
                let [variable, name] = &call.raw_arguments[..] else {
                    return None;
                };
                let function = call.metadata.function_name.as_str();
                let is_default = matches!(function, "os.environ.setdefault" | "environ.setdefault");
                let is_set = is_default && unquote(variable) == Some(VARIABLE);
                is_set.then(|| project(unquote(name), file, modules))?
            });
            set.collect::<Vec<_>>()
        };
        Self {
            modules,
            deployed,
            projects: files.iter().flat_map(set).collect(),
        }
    }

    /// The settings module, if `import` of `importer` loads the settings of Django.
    pub fn module_of(
        &self,
        import: &Import,
        importer: &TypedFileRecord,
    ) -> Option<&'a TypedFileRecord> {
        if (import.orig_module.as_str(), import.orig_name.as_str()) != ("django.conf", "settings") {
            return None;
        }
        let path = &importer.file_path;
        if let Some(name) = (self.deployed)(path, VARIABLE) {
            return module(&name, importer, self.modules);
        }
        let around = self
            .projects
            .iter()
            .filter(|p| Path::new(path).starts_with(p.0));
        let (root, settings) = around.clone().max_by_key(|p| p.0.components().count())?;
        let path_of = |settings: Option<&'a TypedFileRecord>| Some(&settings?.file_path);
        let mut nearest = around.filter(|p| p.0 == *root);
        let is_sure = nearest.all(|p| path_of(p.1) == path_of(*settings));
        settings.filter(|_| is_sure)
    }
}

/// The module `name`, as `file` would import it.
fn module<'a>(
    name: &str,
    file: &TypedFileRecord,
    modules: &Modules<'a>,
) -> Option<&'a TypedFileRecord> {
    modules.module_of(&Import::from_parts(name, "", "", "", name), file)
}

/// The settings module `name` that `file` sets, with the directory that its name starts in.
fn project<'a>(
    name: Option<&str>,
    file: &'a TypedFileRecord,
    modules: &Modules<'a>,
) -> Option<(&'a Path, Option<&'a TypedFileRecord>)> {
    let known = name.and_then(|name| Some((name, module(name, file, modules)?)));
    let Some((name, settings)) = known else {
        let root = modules.roots_around(Path::new(&file.file_path)).next()?;
        return Some((root, None));
    };
    let path = Path::new(&settings.file_path);
    let is_package = path.ends_with("__init__.py");
    let above = name.split('.').count() + usize::from(is_package);
    Some((path.ancestors().nth(above)?, Some(settings)))
}
