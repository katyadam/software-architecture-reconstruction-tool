//! Destinations given as a name of an imported project package: `events.OrderTopic`.
//! A string constant is replaced by its value. Any other declaration is recorded, so
//! that two services that read the same one can be told from two that only use the
//! same words (#173).

use std::path::{Path, PathBuf};

use models::ir::{language::Language, language_rules::ProjectFiles, project::TypedFileRecord};
use models::{DestinationField, MessageEdge, Scope, UnresolvedField};
use statix::strings::unquote;

use crate::extraction::{
    module_imports::Packages, source_form::source_form, struct_types::PACKAGE_VARIABLES,
};

enum Declared {
    Literal(String),
    /// Identifies the declaration within the project.
    Definition(String),
}

/// `read` gives a file's text, for `go.mod`.
pub(super) fn bind(files: &mut [TypedFileRecord], read: impl Fn(&Path) -> Option<String>) {
    for (file_at, edge_at, field, declared) in find(files, read) {
        let edge = &mut files[file_at].raw_message_edges[edge_at];
        match declared {
            Declared::Literal(value) => *edge.field_mut(field) = Some(value),
            Declared::Definition(definition) => {
                let mark = UnresolvedField {
                    field,
                    definition: Some(definition),
                    guess: false,
                    known_part: None,
                };
                edge.mark(field, Some(mark));
            }
        }
    }
}

/// What the selectors of all edges declare, with the index of the file and of the edge.
fn find(
    files: &[TypedFileRecord],
    read: impl Fn(&Path) -> Option<String>,
) -> Vec<(usize, usize, DestinationField, Declared)> {
    let is_go = |file: &&TypedFileRecord| file.language == Language::Go;
    let records: Vec<&TypedFileRecord> = files.iter().filter(is_go).collect();
    let mut found = Vec::new();
    let project = ProjectFiles::new(records.iter().map(|f| f.file_path.as_str()));
    let packages = Packages::new(&records, &project, read);
    for (file_at, file) in files.iter().enumerate().filter(|(_, file)| is_go(file)) {
        for (edge_at, edge) in file.raw_message_edges.iter().enumerate() {
            // The text may come from the file with the call or, through a wrapper, from
            // the caller's: both must lead to the same package.
            let caller = records.iter().find(|f| f.file_path == edge.file_path);
            let readers: Vec<_> = std::iter::once(file).chain(caller.copied()).collect();
            for (field, chain) in selectors(edge) {
                let dir = package_dir(&chain, edge, &readers, &packages);
                let declared = dir.and_then(|dir| declaration(&chain, &dir, &records));
                found.extend(declared.map(|declared| (file_at, edge_at, field, declared)));
            }
        }
    }
    found
}

/// The one package directory that `chain` leads to in the `readers` that know its first name.
fn package_dir(
    chain: &str,
    edge: &MessageEdge,
    readers: &[&TypedFileRecord],
    packages: &Packages,
) -> Option<PathBuf> {
    let root = chain.split('.').next()?;
    let known = |file: &&&TypedFileRecord| {
        file.imports.iter().any(|i| i.codeword == root) || package_of(chain, edge, file).is_some()
    };
    let mut dirs = readers
        .iter()
        .filter(known)
        .map(|file| packages.dir_of(package_of(chain, edge, file)?, &file.file_path));
    let dir = dirs.next()??;
    dirs.all(|other| other.as_ref() == Some(&dir))
        .then_some(dir)
}

/// The fields of `edge` that hold a selector and have no definition yet.
fn selectors(edge: &MessageEdge) -> impl Iterator<Item = (DestinationField, String)> + '_ {
    DestinationField::ALL.into_iter().filter_map(|field| {
        let text = edge.field(field)?;
        if unquote(text).is_some() || edge.unresolved(field).is_some() {
            return None;
        }
        Some((field, selector(text, edge)?))
    })
}

/// `text` itself, or the selector in the call that was reduced to its last name.
fn selector(text: &str, edge: &MessageEdge) -> Option<String> {
    let name = |c: char| c.is_alphanumeric() || c == '_';
    // A field of what a package function returns: `config.Load().Topic`.
    let returned = text.split_once('(').and_then(|(function, rest)| {
        let (package, _) = function.split_once('.')?;
        Some(format!("{package}.{}", rest.rsplit_once(").")?.1))
    });
    let text = returned.as_deref().unwrap_or(text);
    if text.contains('.') {
        let chain = text
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(name));
        return chain.then(|| text.to_string());
    }
    let suffix = format!(".{text}");
    edge.call_arguments
        .iter()
        .flat_map(|argument| argument.value.split(|c| !name(c) && c != '.'))
        .find(|token| token.ends_with(&suffix) && !token.starts_with('.'))
        .map(str::to_string)
}

/// Path of the project import that `chain` starts at in the function of `edge`. A local
/// variable or parameter stands for the package it comes from: `cfg := config.Load()`,
/// `cfg *config.Config`. `None`: not from an import.
fn package_of<'a>(chain: &str, edge: &MessageEdge, file: &'a TypedFileRecord) -> Option<&'a str> {
    let root = chain.split('.').next()?;
    let mut functions = file.callables.iter().map(|c| &c.metadata);
    let function = functions.find(|f| f.hash == edge.function_hash);
    let mut locals = file.assignments.iter().filter(|(key, a)| {
        // A wrapper's edge keeps the wrapper's function: then any local of the file counts.
        let own = |name: &String| function.is_none() || *name == edge.function_name;
        // A name bound to itself is a parameter that hides something.
        key.variable_name == root
            && a.value != root
            && matches!(&key.scope, Scope::Function(name) if own(name))
    });
    let parameters = function.iter().flat_map(|f| &f.parameters);
    let parameter = parameters.into_iter().find(|p| p.name == root);
    let origin = match (locals.next(), parameter) {
        (Some((_, local)), _) if locals.next().is_none() => local.value.as_str(),
        (Some(_), _) => return None,
        (None, Some(parameter)) => parameter.datatype.as_deref()?.trim_start_matches('*'),
        (None, None) => chain,
    };
    let (package, _) = origin.split_once('.')?;
    let import = file.imports.iter().find(|i| i.codeword == package)?;
    Some(import.orig_module.as_str())
}

/// What `chain` (`pkg.Name`, `pkg.Var.Field`) declares in the package at `dir`.
fn declaration(chain: &str, dir: &Path, files: &[&TypedFileRecord]) -> Option<Declared> {
    let (_, path) = chain.split_once('.')?;
    let package: Vec<&&TypedFileRecord> = files
        .iter()
        .filter(|f| Path::new(&f.file_path).parent() == Some(dir))
        .collect();
    let variable = path.split('.').next()?;
    let assigned = package.iter().find_map(|f| {
        let mut globals = f.assignments.iter();
        globals.find(|(key, _)| key.scope == Scope::Global && key.variable_name == variable)
    });
    // A function of the package may overwrite the initial value.
    let overwritten = package.iter().any(|f| {
        let mut keys = f.assignments.keys();
        keys.any(|key| key.scope != Scope::Global && key.variable_name == variable)
    });
    if let Some((_, value)) = assigned.filter(|(_, a)| a.literal && path == variable)
        && !overwritten
    {
        return Some(Declared::Literal(source_form(&value.value, true)));
    }
    let typed = |f: &&&TypedFileRecord| {
        let variables = f.declared_types.constants.get(PACKAGE_VARIABLES);
        variables.is_some_and(|v| v.contains_key(variable))
    };
    let own = assigned.is_some() || package.iter().any(typed);
    let field = settings_field(path.rsplit('.').next()?, &package);
    let name = match (own, field) {
        // `config.Topic` may be the variable or, through a local, the field.
        (true, Some(_)) if path == variable => return None,
        (_, Some(field)) => field,
        (true, None) => path.to_string(),
        (false, None) => return None,
    };
    Some(Declared::Definition(format!("{}#{name}", dir.display())))
}

/// `Type.name` when `name` is a field of only one struct of the package and the package
/// has at most one value of that struct: no other field and no second variable has its type.
fn settings_field(name: &str, package: &[&&TypedFileRecord]) -> Option<String> {
    let types = || package.iter().flat_map(|f| &f.declared_types.constants);
    let mut owners =
        types().filter(|(owner, fields)| *owner != PACKAGE_VARIABLES && fields.contains_key(name));
    let (owner, _) = owners.next().filter(|_| owners.next().is_none())?;
    let uses = |of_variables: bool| {
        types()
            .filter(|(holder, _)| (*holder == PACKAGE_VARIABLES) == of_variables)
            .flat_map(|(_, fields)| fields.values())
            .filter(|datatype| {
                let mut words = datatype.split(|c: char| !c.is_alphanumeric() && c != '_');
                // `NewQueue()` may be a value of `Queue` too.
                words.any(|word| word.ends_with(owner.as_str()))
            })
            .count()
    };
    (uses(false) == 0 && uses(true) <= 1).then(|| format!("{owner}.{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::{extract_syntactic, identify, resolve_project_message_edges};

    const CONFIG: &str = "package config\n\nvar AppConfig Config\n\ntype Config struct {\n\tOrderTopic string `mapstructure:\"ORDER_TOPIC\"`\n\tA Queue\n\tB Queue\n}\n\ntype Queue struct {\n\tName string\n}\n\nconst Fixed = \"fixed\"\n\nvar FromEnv = os.Getenv(\"T\")\n";

    /// The topic edge of a service file that subscribes to `topic`.
    fn edge(topic: &str, body: &str) -> MessageEdge {
        let code = format!(
            "package main\n\nimport (\n\t\"shop/shared/config\"\n\t\"shop/svc/kafka\"\n)\n\nfunc main() {{\n\t{body}\n\tkafka.RegisterConsumer({topic})\n}}\n"
        );
        let mut files: Vec<TypedFileRecord> = [
            ("p/svc/main.go", code.as_str()),
            ("p/shared/config/c.go", CONFIG),
        ]
        .map(|(path, code)| extract_syntactic(code, path).unwrap().into())
        .into();
        files.iter_mut().for_each(identify);
        resolve_project_message_edges(&mut files);
        bind(&mut files, |path| {
            (path == Path::new("p/go.mod")).then(|| "module shop\n".to_string())
        });
        files[0].raw_message_edges.remove(0).item
    }

    fn definition(topic: &str, body: &str) -> Option<String> {
        let edge = edge(topic, body);
        edge.unresolved(DestinationField::Topic)?.definition.clone()
    }

    #[test]
    fn package_constant_is_its_value() {
        assert_eq!(edge("config.Fixed", "").topic.as_deref(), Some("\"fixed\""));
    }

    #[test]
    fn settings_field_is_one_definition_however_it_is_reached() {
        let want = Some("p/shared/config#Config.OrderTopic".to_string());
        assert_eq!(definition("config.AppConfig.OrderTopic", ""), want);
        let local = "config := config.LoadConfig(\".\")";
        assert_eq!(definition("config.OrderTopic", local), want);
        assert_eq!(
            definition("config.FromEnv", ""),
            Some("p/shared/config#FromEnv".to_string())
        );
    }

    #[test]
    fn overwritten_variable_is_no_value() {
        let config = "package config\n\nvar Topic = \"events\"\n\nfunc init() {\n\tTopic = os.Getenv(\"T\")\n}\n";
        let declared = |code: &str| {
            let file: TypedFileRecord = extract_syntactic(code, "p/c.go").unwrap().into();
            declaration("config.Topic", Path::new("p"), &[&file])
        };
        assert!(matches!(declared(config), Some(Declared::Definition(_))));
        let fixed = config.replace("\tTopic = os", "\t_ = os");
        assert!(matches!(declared(&fixed), Some(Declared::Literal(_))));
    }

    #[test]
    fn field_of_a_repeated_struct_needs_the_whole_path() {
        assert_eq!(
            definition("config.AppConfig.A.Name", ""),
            Some("p/shared/config#AppConfig.A.Name".to_string())
        );
        assert_eq!(definition("config.A.Name", "config := config.Load()"), None);
    }

    #[test]
    fn local_variable_stands_for_its_package() {
        let want = Some("p/shared/config#Config.OrderTopic".to_string());
        assert_eq!(definition("cfg.OrderTopic", "cfg := config.Load()"), want);
    }

    #[test]
    fn two_variables_of_one_struct_are_two_definitions() {
        let config = "package config\n\ntype Queue struct {\n\tName string\n}\n\nvar (\n\tA = Queue{}\n\tB Queue\n)\n";
        let types = extract_syntactic(config, "p/c.go").unwrap().declared_types;
        assert_eq!(types.constants[PACKAGE_VARIABLES].len(), 2);
        let file: TypedFileRecord = extract_syntactic(config, "p/c.go").unwrap().into();
        assert_eq!(settings_field("Name", &[&&file]), None);
    }

    #[test]
    fn variable_of_another_origin_is_no_definition() {
        assert_eq!(definition("config.OrderTopic", "config := other()"), None);
    }
}
