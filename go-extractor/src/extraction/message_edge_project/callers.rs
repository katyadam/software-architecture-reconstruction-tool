//! The calls that surely run a function of the project, by import path and declared type. A
//! name alone is no sign: every service may have its own `Send`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use models::ir::{language::Language, language_rules::ProjectFiles, project::TypedFileRecord};
use models::{Import, Namespace, ParsedCallStatement, ParsedCallable, Scope};

use super::struct_fields::Structs;
use crate::extraction::{
    kafka_message_edges::FIELDS, module_imports::Packages, source_form::merged_source_bindings,
};

const ARGUMENTS: char = '(';

/// What gives a value: `events.Client{}` or `events.NewClient()`.
#[derive(PartialEq)]
enum Origin {
    Type,
    Function,
}

/// A call with its file and the function it is in.
pub(crate) type Call<'a> = (
    &'a TypedFileRecord,
    &'a ParsedCallStatement,
    &'a ParsedCallable,
);

pub(crate) struct Callers<'a> {
    packages: Packages<'a>,
    structs: Structs<'a>,
    /// By name of the called function.
    calls: HashMap<&'a str, Vec<(&'a TypedFileRecord, &'a ParsedCallStatement)>>,
    /// How many functions and methods have a name.
    declared: HashMap<&'a str, usize>,
    /// By package directory.
    files: HashMap<&'a Path, Vec<&'a TypedFileRecord>>,
}

impl<'a> Callers<'a> {
    /// `read` gives a file's text, for `go.mod`.
    pub(crate) fn new(
        files: &'a [TypedFileRecord],
        project: &'a ProjectFiles,
        read: impl Fn(&Path) -> Option<String>,
    ) -> Self {
        let go: Vec<_> = files
            .iter()
            .filter(|f| f.language == Language::Go)
            .collect();
        let mut calls = HashMap::<_, Vec<_>>::new();
        let mut declared = HashMap::<_, usize>::new();
        let mut by_directory = HashMap::<_, Vec<_>>::new();
        for file in &go {
            by_directory.entry(directory(file)).or_default().push(*file);
            for call in &file.call_statements {
                let function = call.metadata.function_name.as_str();
                let name = function.rsplit('.').next().unwrap_or(function);
                calls.entry(name).or_default().push((*file, call));
            }
            for callable in &file.callables {
                *declared.entry(callable.metadata.name.as_str()).or_default() += 1;
            }
        }
        Self {
            packages: Packages::new(&go, project, read),
            structs: Structs::new(files),
            calls,
            declared,
            files: by_directory,
        }
    }

    pub(super) fn files_in(&self, dir: &Path) -> impl Iterator<Item = &'a TypedFileRecord> {
        self.files.get(dir).into_iter().flatten().copied()
    }

    /// The calls of `target`, a function of `file`.
    /// `by_interface`: also calls through an interface, if only one method has the name.
    pub(crate) fn of(
        &self,
        target: &ParsedCallable,
        file: &TypedFileRecord,
        by_interface: bool,
    ) -> Vec<Call<'a>> {
        let named = self.calls.get(target.metadata.name.as_str());
        let calls = named.into_iter().flatten().copied();
        self.among(calls, target, file, by_interface)
    }

    /// Those of `calls` that run `target`, a function of `file`.
    pub(crate) fn among<'c>(
        &self,
        calls: impl Iterator<Item = (&'c TypedFileRecord, &'c ParsedCallStatement)>,
        target: &ParsedCallable,
        file: &TypedFileRecord,
        by_interface: bool,
    ) -> Vec<Call<'c>> {
        calls
            .filter(|(_, call)| {
                let (given, taken) = (call.metadata.arguments.len(), &target.metadata);
                // Parameters like `headers ...Header` are not in the list.
                let is_variadic = taken.signature.contains("...");
                given == taken.parameters.len() || is_variadic && given > taken.parameters.len()
            })
            .filter_map(|(caller, call)| Some((caller, call, enclosing(call, caller)?)))
            .filter(|(caller, call, within)| {
                let name = &call.metadata.function_name;
                let receiver = name.rsplit_once('.').map(|(receiver, _)| receiver);
                match (&target.metadata.namespace, receiver) {
                    (Namespace::Module(_), None) => directory(caller) == directory(file),
                    (Namespace::Module(_), Some(package)) => {
                        !is_local(package, caller, within)
                            && self.package(package, caller).as_deref() == Some(directory(file))
                    }
                    (Namespace::Class(_), None) => false,
                    (Namespace::Class(class), Some(receiver)) => {
                        let datatype = self.type_of(receiver, caller, within);
                        datatype.is_some_and(|(dir, name)| {
                            (dir == directory(file) && name == *class)
                                || (by_interface && self.is_only_method(target, &dir, &name))
                        })
                    }
                }
            })
            .collect()
    }

    /// Whether the type `name` is an interface that only `target` can stand behind.
    fn is_only_method(&self, target: &ParsedCallable, dir: &Path, name: &str) -> bool {
        let mut types = self.files_in(dir).map(|file| &file.declared_types);
        self.declared.get(target.metadata.name.as_str()) == Some(&1)
            && types.any(|t| t.mentioned.contains(name) && !t.constants.contains_key(name))
    }

    /// Package directory and name of the type of `receiver`, if the project declares it.
    fn type_of(
        &self,
        receiver: &str,
        file: &TypedFileRecord,
        within: &ParsedCallable,
    ) -> Option<(PathBuf, String)> {
        let (origin, name, file) = self.origin(receiver, file, within)?;
        if origin == Origin::Type {
            return self.named_type(&name, file);
        }
        // The first result of `events.NewClient(..)`.
        let (dir, name) = self.named_type(&name, file)?;
        let functions = self.files_in(&dir).flat_map(|file| {
            let functions = file.callables.iter().map(|c| &c.metadata);
            functions.map(move |function| (file, function))
        });
        let is_function = |namespace: &Namespace| matches!(namespace, Namespace::Module(_));
        let mut named = functions.filter(|(_, f)| f.name == name && is_function(&f.namespace));
        let (file, function) = named.next()?;
        let result = function.return_type.as_deref()?.trim_start_matches('(');
        // `(client *Client, err error)`
        let first = result.split([',', ')']).next()?;
        self.named_type(first.split_whitespace().last()?, file)
    }

    /// Import path of the library that the type or value of `receiver` comes from, if known.
    pub(super) fn library<'s>(
        &'s self,
        receiver: &str,
        file: &'s TypedFileRecord,
        within: &'s ParsedCallable,
    ) -> Option<&'s str> {
        let (_, name, file) = self.origin(receiver, file, within)?;
        let (alias, _) = name.trim_start_matches(['*', '&']).split_once('.')?;
        let import = file.imports.iter().find(|i| is_named(i, alias))?;
        let is_library = self.package(alias, file).is_none();
        is_library.then_some(import.orig_module.as_str())
    }

    /// The name of the type of `receiver`, or of the function that returns it, as written in the
    /// given file.
    fn origin<'s>(
        &'s self,
        receiver: &str,
        file: &'s TypedFileRecord,
        within: &'s ParsedCallable,
    ) -> Option<(Origin, String, &'s TypedFileRecord)> {
        let scope = Scope::Function(within.metadata.signature.clone());
        let bindings = merged_source_bindings(&file.assignments, &scope);
        let value = bindings.get(receiver).map_or(receiver, String::as_str);
        let Some(end) = value.find([FIELDS, ARGUMENTS]) else {
            let (datatype, file) = self.structs.type_of(value, within, file)?;
            return Some((Origin::Type, datatype.to_string(), file));
        };
        let origin = match value[end..].starts_with(FIELDS) {
            true => Origin::Type,
            false => Origin::Function,
        };
        Some((origin, value[..end].to_string(), file))
    }

    /// Package directory and name of `name` as written in `file`: `*events.Client`.
    fn named_type(&self, name: &str, file: &TypedFileRecord) -> Option<(PathBuf, String)> {
        let name = name.trim().trim_start_matches(['*', '&']);
        let (dir, name) = match name.split_once('.') {
            Some((package, name)) => (self.package(package, file)?, name),
            None => (directory(file).to_path_buf(), name),
        };
        Some((dir, name.to_string()))
    }

    /// Directory of the project package that `file` imports as `alias`.
    fn package(&self, alias: &str, file: &TypedFileRecord) -> Option<PathBuf> {
        let mut imports = file.imports.iter();
        let dir_of = |import: &Import| self.packages.dir_of(&import.orig_module, &file.file_path);
        if let Some(import) = imports.clone().find(|i| i.codeword == alias) {
            return dir_of(import);
        }
        // A package may have another name than its directory.
        imports.find_map(|import| {
            let dir = dir_of(import)?;
            let is_package = |file: &TypedFileRecord| file.declared_types.package == alias;
            let found = self.files_in(&dir).any(is_package);
            found.then_some(dir)
        })
    }
}

/// The function of `file` that `call` is in.
pub(super) fn enclosing<'a>(
    call: &ParsedCallStatement,
    file: &'a TypedFileRecord,
) -> Option<&'a ParsedCallable> {
    let hash = call.metadata.enclosing_function_hash.as_ref()?;
    file.callables.iter().find(|c| c.metadata.hash == *hash)
}

pub(super) fn directory(file: &TypedFileRecord) -> &Path {
    Path::new(&file.file_path).parent().unwrap_or(Path::new(""))
}

/// Whether the package of `import` may be `name`: that of `nats.go` or `kafka-go` is `nats` or
/// `kafka`.
pub(super) fn is_named(import: &Import, name: &str) -> bool {
    let word = import.codeword.as_str();
    let short = word.strip_suffix("-go").or(word.strip_suffix(".go"));
    word == name || short == Some(name)
}

/// Whether `name` is a parameter or variable of `function`, which hides an import.
pub(crate) fn is_local(name: &str, file: &TypedFileRecord, function: &ParsedCallable) -> bool {
    let mut parameters = function.metadata.parameters.iter();
    parameters.any(|p| p.name == name)
        || file.assignments.keys().any(|key| {
            let scope = Scope::Function(function.metadata.signature.clone());
            key.variable_name == name && key.scope == scope
        })
}
