//! Constants that a file reads as attributes of a module it imports: `settings.BASE_URL` (#198).

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use models::{
    Scope,
    ir::{
        language::Language,
        project::{ProjectIR, TypedFileRecord},
    },
};
use statix::{
    call_site::{bound_names, count_bindings},
    env_lookup::{key, unknown_key},
};

use crate::{
    language_rules::{LANGUAGES, rules},
    pipeline::pass3::{
        environment::{
            pass_attr::PerFileAttrMap,
            pass_module::{MODULE_CALLABLE_NAME, PerFileModuleConsts},
        },
        language_backend::evaluation_for,
    },
};

/// The names that stand for a module, by file.
#[derive(Debug, Default)]
pub(super) struct ImportedModules {
    /// Importer -> name and file of each module.
    names: HashMap<String, Vec<(String, String)>>,
    modules: HashMap<String, Module>,
}

/// The global names of a module.
#[derive(Debug)]
struct Module {
    language: Language,
    bound: HashSet<String>,
    /// Those that it assigns once and does not import.
    constants: Vec<String>,
}

impl ImportedModules {
    pub fn of(project_ir: &ProjectIR, attrs: &PerFileAttrMap) -> Self {
        let deployed = |file: &str, name: &str| {
            let own = attrs.get(file)?;
            let unknown = own.get(&unknown_key(name));
            unknown.or_else(|| own.get(&key(name))).cloned()
        };
        let by_path: HashMap<&str, &TypedFileRecord> = project_ir
            .files
            .iter()
            .map(|file| (file.file_path.as_str(), file))
            .collect();
        let mut found = Self::default();
        for language in LANGUAGES {
            let files = project_ir.files.iter().filter(|f| f.language == language);
            let files: Vec<_> = files.collect();
            for import in rules(language).imported_modules(&files, &deployed) {
                let at = |path: &String| by_path.get(path.as_str()).copied();
                let (Some(importer), Some(module)) = (at(&import.importer), at(&import.module))
                else {
                    continue;
                };
                if binds(importer, &import.name) {
                    continue;
                }
                let names = found.names.entry(import.importer).or_default();
                names.push((import.name, import.module.clone()));
                let modules = found.modules.entry(import.module);
                modules.or_insert_with(|| Module::of(module));
            }
        }
        found
    }

    /// Each constant that `file` can read, by its dotted name there, with its value.
    pub fn constants<'a>(
        &'a self,
        file: &'a str,
        consts: &'a PerFileModuleConsts,
        attrs: &'a PerFileAttrMap,
    ) -> impl Iterator<Item = (String, String)> + 'a {
        let names = self.names.get(file).into_iter().flatten();
        let names = names.filter_map(|(name, path)| Some((name, path, self.modules.get(path)?)));
        names.flat_map(move |(name, path, module)| {
            let consts = consts.seen_by(file, path, attrs);
            module.constants.iter().filter_map(move |constant| {
                // ponytail: `cli` without `--scrape` gets no value for a lookup with a default;
                // its text as value would hide the call from path matching.
                let value = module.filled(consts.get(path, constant, attrs)?, &|name| {
                    consts.get(path, name, attrs)
                })?;
                Some((format!("{name}.{constant}"), value))
            })
        })
    }

    /// Those of `constants` that a global of `file` is assigned from.
    pub fn read_by_globals<'a>(
        &'a self,
        file: &'a TypedFileRecord,
        consts: &'a PerFileModuleConsts,
        attrs: &'a PerFileAttrMap,
    ) -> impl Iterator<Item = (String, String)> + 'a {
        let is_read = |name: &str| {
            let mut assigned = file.assignments.iter();
            assigned.any(|(key, assignment)| {
                matches!(key.scope, Scope::Global) && assignment.value.contains(name)
            })
        };
        let constants = self.constants(&file.file_path, consts, attrs);
        constants.filter(move |(name, _)| is_read(name))
    }
}

/// Whether code of `file` also binds the first word of `name`, or an attribute of it.
// ponytail: for the whole file, as an environment has no scopes; a function with a parameter
// `settings` hides the module from the others too.
fn binds(file: &TypedFileRecord, name: &str) -> bool {
    let root = name.split('.').next().unwrap_or(name);
    let is_class = file.entities.iter().any(|class| class.name == root);
    is_class
        || file.callables.iter().any(|function| {
            function.metadata.parameters.iter().any(|p| p.name == root)
                || bound_names(&function.ast.statements)
                    .iter()
                    .any(|bound| bound.split('.').next() == Some(root))
        })
}

impl Module {
    fn of(file: &TypedFileRecord) -> Self {
        let mut callables = file.callables.iter();
        let body = callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME);
        let statements = body.map_or(&[][..], |body| &body.ast.statements);
        let globals = file.assignments.keys();
        let globals = globals.filter(|key| matches!(key.scope, Scope::Global));
        let globals: Vec<&String> = globals.map(|key| &key.variable_name).collect();
        let imported: HashSet<&String> = file.imports.iter().map(|i| &i.codeword).collect();
        // A second binding that has no known value, as `X += y`, would leave the first value.
        let is_constant =
            |name: &&&String| !imported.contains(*name) && count_bindings(statements, name) == 1;
        let constants = globals.iter().filter(is_constant);
        Self {
            language: file.language,
            constants: constants.map(|name| name.to_string()).collect(),
            bound: globals.into_iter().chain(imported).cloned().collect(),
        }
    }

    /// `text` with the values that its holes have in the module: the importer may have others.
    /// `None` if one is not known.
    fn filled<'v>(&self, text: &str, value_of: &dyn Fn(&str) -> Option<&'v str>) -> Option<String> {
        let is_known = Cell::new(true);
        let fill = |name: &str| {
            let value = value_of(name).filter(|value| !value.contains('{'));
            is_known.set(is_known.get() && (value.is_some() || !self.bound.contains(name)));
            value
                .filter(|_| self.bound.contains(name))
                .map(str::to_string)
        };
        let filled = evaluation_for(self.language)?
            .matcher()
            .fill_holes(text, &fill);
        is_known.get().then_some(filled)
    }
}
