//! Names that stand for a module, so that `name.X` is the constant `X` of that module (#198).

use std::collections::BTreeMap;
use std::path::Path;

use models::ir::language_rules::{Deployed, ImportedModule};
use models::ir::project::TypedFileRecord;

use super::django_settings::DjangoSettings;
use crate::extraction::module_imports::{Modules, installed_roots};

/// `exists`: see [`crate::extraction::module_imports::import_edges`].
pub fn imported_modules(
    files: &[&TypedFileRecord],
    exists: impl Fn(&Path) -> bool,
    deployed: &Deployed,
) -> Vec<ImportedModule> {
    let modules = Modules::new(files.iter().copied(), installed_roots(files, exists));
    let django = DjangoSettings::new(files, &modules, deployed);
    let mut found = Vec::new();
    for file in files {
        // By name; `None` if its imports do not lead to one module.
        let mut names: BTreeMap<&str, Option<&str>> = BTreeMap::new();
        for import in &file.imports {
            let module = modules
                .module_of(import, file)
                .or_else(|| django.module_of(import, file))
                .map(|module| module.file_path.as_str());
            let known = names.entry(&import.codeword).or_insert(module);
            if *known != module {
                *known = None;
            }
        }
        found.extend(names.into_iter().filter_map(|(name, module)| {
            Some(ImportedModule {
                importer: file.file_path.clone(),
                name: name.to_string(),
                module: module?.to_string(),
            })
        }));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::parse::extract_syntactic;

    const SETUP: &str = "import os\nos.environ.setdefault('DJANGO_SETTINGS_MODULE', 'app.conf')\n";
    const DJANGO: &str = "from django.conf import settings\n";

    /// `name -> module` for the names in `r/a/v.py`.
    fn names(code: &str, files: &[(&str, &str)], deployed: Option<&str>) -> Vec<String> {
        let all = files.iter().copied().chain([("r/a/v.py", code)]);
        let records: Vec<TypedFileRecord> = all
            .map(|(path, code)| extract_syntactic(code, path).unwrap().into())
            .collect();
        let refs: Vec<&TypedFileRecord> = records.iter().collect();
        let deployed = |_: &str, name: &str| {
            let value = deployed.filter(|_| name == "DJANGO_SETTINGS_MODULE");
            value.map(str::to_string)
        };
        let found = imported_modules(&refs, |_| false, &deployed).into_iter();
        let own = found.filter(|m| m.importer == "r/a/v.py");
        own.map(|m| format!("{} -> {}", m.name, m.module)).collect()
    }

    #[test]
    fn import_forms() {
        let files = [
            ("r/a/p/__init__.py", "from . import re as facade\nobj = 1\n"),
            ("r/a/p/conf.py", "conf = 1\n"),
            ("r/a/p/re.py", ""),
            ("r/a/p/obj.py", ""),
            ("r/b/other.py", ""),
        ];
        for (code, expected) in [
            ("import p.conf", &["p.conf -> r/a/p/conf.py"][..]),
            ("import p.conf as c", &["c -> r/a/p/conf.py"]),
            ("from p import conf", &["conf -> r/a/p/conf.py"]),
            ("from .p import conf as c", &["c -> r/a/p/conf.py"]),
            ("from p import facade", &["facade -> r/a/p/re.py"]),
            // Names in a module, also if they are called like it or like a submodule.
            ("from p.conf import conf", &[]),
            ("from p import obj", &[]),
            // Of another service.
            ("import other", &[]),
            ("from p import conf\nfrom p import re as conf", &[]),
        ] {
            assert_eq!(
                names(&format!("{code}\n"), &files, None),
                expected,
                "{code}"
            );
        }
    }

    #[test]
    fn django_settings_of_the_nearest_project() {
        let conf = ("r/a/app/conf.py", "");
        let own = [("r/a/manage.py", SETUP), conf];
        let expected = ["settings -> r/a/app/conf.py"];
        assert_eq!(names(DJANGO, &own, None), expected);
        // Set up in a file of the package.
        let wsgi = [
            ("r/a/app/__init__.py", ""),
            ("r/a/app/wsgi.py", SETUP),
            conf,
        ];
        assert_eq!(names(DJANGO, &wsgi, None), expected);
        let around = [("r/manage.py", SETUP), ("r/app/conf.py", "")];
        assert_eq!(names(DJANGO, &[&own[..], &around].concat(), None), expected);
        let other = [("r/b/manage.py", SETUP), ("r/b/app/conf.py", "")];
        assert!(names(DJANGO, &other, None).is_empty());
        assert!(names(DJANGO, &[conf], None).is_empty());
    }

    #[test]
    fn django_settings_that_are_not_sure() {
        let prod = SETUP.replace("app.conf", "app.prod");
        let files = [
            ("r/a/manage.py", SETUP),
            ("r/a/app/conf.py", ""),
            ("r/a/app/prod.py", ""),
        ];
        let two = [&files[..], &[("r/a/app/wsgi.py", &prod)]].concat();
        assert!(names(DJANGO, &two, None).is_empty());
        let deployed = names(DJANGO, &two, Some("app.prod"));
        assert_eq!(deployed, ["settings -> r/a/app/prod.py"]);
        for name in ["'app.gone'", "'app.' + env"] {
            let unknown = SETUP.replace("'app.conf'", name);
            let around = [("r/manage.py", SETUP), ("r/app/conf.py", "")];
            let nested = [&around[..], &[("r/a/manage.py", &unknown)]].concat();
            assert!(names(DJANGO, &nested, None).is_empty(), "{name}");
        }
        // Set to a value that is not known.
        assert!(names(DJANGO, &files, Some("")).is_empty());
    }
}
