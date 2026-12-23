//! Destinations given as a name of an imported project package: `events.OrderTopic`.
//! A string constant is replaced by its value. Any other declaration is recorded, so
//! that two services that read the same one can be told from two that only use the
//! same words (#173).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use models::ir::{language::Language, language_rules::ProjectFiles, project::TypedFileRecord};
use models::{DestinationField, Import, MessageEdge, Scope, UnresolvedField};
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
    let mut found = Vec::new();
    {
        let go: Vec<(usize, &TypedFileRecord)> = files
            .iter()
            .enumerate()
            .filter(|(_, file)| file.language == Language::Go)
            .collect();
        let records: Vec<&TypedFileRecord> = go.iter().map(|(_, file)| *file).collect();
        let selectors: Vec<_> = go
            .iter()
            .flat_map(|(at, file)| {
                let edges = file.raw_message_edges.iter().enumerate();
                edges.flat_map(move |(edge_at, edge)| {
                    selectors(edge).map(move |(field, chain)| (*at, edge_at, edge, field, chain))
                })
            })
            .collect();
        if selectors.is_empty() {
            return;
        }
        let project = ProjectFiles::new(records.iter().map(|f| f.file_path.as_str()));
        let packages = Packages::new(&records, &project, read);
        for (file_at, edge_at, edge, field, chain) in selectors {
            // The text may come from the file with the call or, through a wrapper, from
            // the caller's: both must lead to the same package.
            let caller = records.iter().find(|f| f.file_path == edge.file_path);
            let dirs: BTreeSet<Option<PathBuf>> = std::iter::once(&files[file_at])
                .chain(caller.copied())
                .filter(|file| file.imports.iter().any(|i| imports_as(i, &chain)))
                .map(|file| packages.dir_of(imported_as(&chain, edge, file)?, &file.file_path))
                .collect();
            let declared = match dirs.first() {
                Some(Some(dir)) if dirs.len() == 1 => declaration(&chain, dir, &records),
                _ => None,
            };
            found.extend(declared.map(|declared| (file_at, edge_at, field, declared)));
        }
    }
    for (file_at, edge_at, field, declared) in found {
        let edge = &mut files[file_at].raw_message_edges[edge_at];
        match declared {
            Declared::Literal(value) => *edge.field_mut(field) = Some(value),
            Declared::Definition(definition) => {
                let definition = Some(definition);
                edge.mark(field, Some(UnresolvedField { field, definition }));
            }
        }
    }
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

fn imports_as(import: &Import, chain: &str) -> bool {
    chain.split('.').next() == Some(import.codeword.as_str())
}

/// Path of the import `chain` starts at in the function of `edge`. A local variable of
/// that name must come from the package: `config := config.Load()`.
fn imported_as<'a>(chain: &str, edge: &MessageEdge, file: &'a TypedFileRecord) -> Option<&'a str> {
    let import = file.imports.iter().find(|i| imports_as(i, chain))?;
    let root = import.codeword.as_str();
    let local = file.assignments.iter().find(|(key, _)| {
        key.variable_name == root
            && matches!(&key.scope, Scope::Function(name) if *name == edge.function_name)
    });
    let foreign = local.is_some_and(|(_, a)| !a.value.starts_with(&format!("{root}.")));
    let parameter = file.callables.iter().any(|c| {
        c.metadata.hash == edge.function_hash
            && c.metadata.parameters.iter().any(|p| p.name == root)
    });
    (!foreign && !parameter).then_some(import.orig_module.as_str())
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
    if let Some((_, value)) = assigned.filter(|(_, a)| a.literal && path == variable) {
        return Some(Declared::Literal(source_form(&value.value, true)));
    }
    let typed = |f: &&&TypedFileRecord| {
        let variables = f.declared_types.constants.get(PACKAGE_VARIABLES);
        variables.is_some_and(|v| v.contains_key(variable))
    };
    let name = settings_field(path.rsplit('.').next()?, &package)
        .or_else(|| (assigned.is_some() || package.iter().any(typed)).then(|| path.to_string()))?;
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
                words.any(|word| word == owner)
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
        files[0].raw_message_edges.remove(0)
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
    fn field_of_a_repeated_struct_needs_the_whole_path() {
        assert_eq!(
            definition("config.AppConfig.A.Name", ""),
            Some("p/shared/config#AppConfig.A.Name".to_string())
        );
        assert_eq!(definition("config.A.Name", "config := config.Load()"), None);
    }

    #[test]
    fn variable_of_another_origin_is_no_definition() {
        assert_eq!(definition("config.OrderTopic", "config := other()"), None);
    }
}
