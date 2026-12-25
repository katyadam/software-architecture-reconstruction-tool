//! Declared types of the parameters and struct fields of a Go project.

use std::collections::HashMap;

use models::ir::{language::Language, project::TypedFileRecord};
use models::{Namespace, ParsedCallable};

use super::values::method_receiver_name;
use crate::extraction::shared::package_path;

/// The file that declares a struct, and the types of its fields.
type Declaration<'a> = (&'a TypedFileRecord, HashMap<&'a str, &'a str>);

/// By package directory and name of the struct.
pub(super) struct Structs<'a>(HashMap<(String, &'a str), Declaration<'a>>);

impl<'a> Structs<'a> {
    pub(super) fn new(files: &'a [TypedFileRecord]) -> Self {
        let go = files.iter().filter(|f| f.language == Language::Go);
        let structs = go.flat_map(|file| {
            let structs = file.declared_types.constants.iter();
            structs.map(move |(name, fields)| {
                let fields = fields.iter().map(|(f, t)| (f.as_str(), t.as_str()));
                let key = (package_path(&file.file_path), name.as_str());
                (key, (file, fields.collect()))
            })
        });
        Self(structs.collect())
    }

    /// Declared type of the parameter `value`, or of the field `value` of the receiver or of
    /// a parameter, and the file that declares it.
    pub(super) fn type_of<'s>(
        &'s self,
        value: &str,
        callable: &'s ParsedCallable,
        file: &'s TypedFileRecord,
    ) -> Option<(&'s str, &'s TypedFileRecord)> {
        let (root, field) = match value.split_once('.') {
            Some((root, field)) => (root, Some(field)),
            None => (value, None),
        };
        let parameters = &callable.metadata.parameters;
        let parameter = parameters.iter().find(|p| p.name == root);
        let datatype = match (&callable.metadata.namespace, parameter) {
            (_, Some(parameter)) => parameter.datatype.as_deref()?,
            (Namespace::Class(name), None) if method_receiver_name(callable) == Some(root) => name,
            _ => return None,
        };
        let Some(field) = field else {
            return Some((datatype, file));
        };
        let name = datatype.trim_start_matches('*');
        let package = package_path(&file.file_path);
        let (file, fields) = self.0.get(&(package, name))?;
        Some((fields.get(field)?, file))
    }
}
