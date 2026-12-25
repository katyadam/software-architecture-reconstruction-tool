//! The calls that surely run a function of the project, by import path and declared type. A
//! name alone is no sign: every service may have its own `Send`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use models::ir::{language::Language, language_rules::ProjectFiles, project::TypedFileRecord};
use models::{Namespace, ParsedCallStatement, ParsedCallable, Scope};

use super::struct_fields::Structs;
use crate::extraction::{
    kafka_message_edges::FIELDS, module_imports::Packages, source_form::merged_source_bindings,
};

/// A call with its file and the function it is in.
pub(super) type Call<'a> = (
    &'a TypedFileRecord,
    &'a ParsedCallStatement,
    &'a ParsedCallable,
);

pub(super) struct Callers<'a> {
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
    pub(super) fn new(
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
    pub(super) fn of(
        &self,
        target: &ParsedCallable,
        file: &TypedFileRecord,
        by_interface: bool,
    ) -> Vec<Call<'a>> {
        let named = self.calls.get(target.metadata.name.as_str());
        let calls = named.into_iter().flatten().copied();
        calls
            .filter(|(_, call)| call.metadata.arguments.len() == target.metadata.parameters.len())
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
        let scope = Scope::Function(within.metadata.signature.clone());
        let bindings = merged_source_bindings(&file.assignments, &scope);
        let value = bindings.get(receiver).map_or(receiver, String::as_str);
        if let Some((datatype, _)) = value.split_once(FIELDS) {
            return self.named_type(datatype, file);
        }
        let Some((function, _)) = value.split_once('(') else {
            let (datatype, file) = self.structs.type_of(value, within, file)?;
            return self.named_type(datatype, file);
        };
        // The first result of `events.NewClient(..)`.
        let (dir, name) = self.named_type(function, file)?;
        let functions = self.files_in(&dir).flat_map(|file| {
            let functions = file.callables.iter().map(|c| &c.metadata);
            functions.map(move |function| (file, function))
        });
        let is_function = |namespace: &Namespace| matches!(namespace, Namespace::Module(_));
        let mut named = functions.filter(|(_, f)| f.name == name && is_function(&f.namespace));
        let (file, function) = named.next()?;
        let result = function.return_type.as_deref()?.trim_start_matches('(');
        self.named_type(result.split([',', ')']).next()?, file)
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
        let import = file.imports.iter().find(|i| i.codeword == alias)?;
        self.packages.dir_of(&import.orig_module, &file.file_path)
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

/// Whether `name` is a parameter or variable of `function`, which hides an import.
fn is_local(name: &str, file: &TypedFileRecord, function: &ParsedCallable) -> bool {
    let mut parameters = function.metadata.parameters.iter();
    parameters.any(|p| p.name == name)
        || file.assignments.keys().any(|key| {
            let scope = Scope::Function(function.metadata.signature.clone());
            key.variable_name == name && key.scope == scope
        })
}
