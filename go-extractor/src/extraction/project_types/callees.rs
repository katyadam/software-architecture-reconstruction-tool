//! What a call runs: the type whose method it is, or the package of a function.

use models::{Namespace, ParsedCallable, ir::project::TypedFileRecord, source_code::SourceSpan};

use super::project::{Place, Project};
use super::types::Struct;
use crate::extraction::{
    imports::default_alias, shared::package_path, struct_types::PACKAGE_VARIABLES,
};

impl Struct {
    /// What declares `callable`; a function has the empty name.
    pub(in crate::extraction) fn of(callable: &ParsedCallable) -> Self {
        let name = match &callable.metadata.namespace {
            Namespace::Class(name) => name.clone(),
            _ => String::new(),
        };
        let dir = package_path(&callable.metadata.file_path);
        Self { dir, name }
    }
}

impl<'a> Project<'a> {
    /// What declares the function or method that the call at `span` of a file runs. `None` if that
    /// is not sure: an interface, for which several types can stand, or an unknown receiver.
    pub(in crate::extraction) fn owner(&'a self, at: usize, span: &SourceSpan) -> Option<Struct> {
        let file = self.source(at)?;
        let (root, start, end) = (file.tree.root_node(), span.start_byte, span.end_byte);
        let node = root.descendant_for_byte_range(start as usize, end as usize)?;
        let callee = Place { node, file }.field("function")?;
        if let Some(function) = self.function(callee) {
            let (dir, name) = (function.file.dir(), String::new());
            return Some(Struct { dir, name });
        }
        let (operand, name) = (callee.field("operand")?, callee.field("field")?.text());
        if self.is_import(operand) {
            let found = self.named_type(&format!("*{}", callee.text()), file)?;
            return self.is_library(&found).then_some(found);
        }
        self.is_unsure.set(Some(false));
        let types = self.with_embedded(self.any_type_of(operand)?, name);
        for holder in &types {
            let declaration = self.declaration(holder);
            // Another type of that name, in a function.
            let is_hidden = file.code.contains(&format!("\ttype {} ", holder.name));
            if is_hidden || self.is_unsure.get() == Some(true) || self.has_alias(holder, name) {
                return None;
            }
            if self.method(holder, name).is_some() {
                return Some(holder.clone());
            }
            let mut members = self.members(holder).into_iter();
            if members.any(|(_, member)| member.split('(').next() == Some(name))
                || self.has_field(holder, name)
                || declaration.is_none() && !self.is_library(holder)
            {
                return None;
            }
        }
        types.last().cloned()
    }

    /// Does the package of `holder` have a method `name` of no declared type? Its receiver can be
    /// another name of `holder`: `type Bus = Broker`.
    fn has_alias(&self, holder: &Struct, name: &str) -> bool {
        let files = self.files_in(&holder.dir).iter();
        let methods = files.flat_map(|at| &self.records[*at].callables);
        let mut owners = methods.filter(|m| m.metadata.name == name).map(Struct::of);
        owners.any(|own| !own.name.is_empty() && !self.is_declared(&own))
    }

    pub(super) fn is_declared(&self, found: &Struct) -> bool {
        let files = self.files_in(&found.dir).iter();
        let mut types = files.map(|at| &self.records[*at].declared_types);
        types.any(|types| types.members.contains_key(&found.name))
    }

    /// Is `found` a type of a library that no type of the project can stand for? Its name can be
    /// that of a package of the project, or, after `import _ "x/bus"`, of a variable.
    pub(super) fn is_library(&self, found: &Struct) -> bool {
        let dir = default_alias(&found.dir);
        let name = dir.trim_start_matches("go-");
        let is_named = |file: &&TypedFileRecord| {
            let types = &file.declared_types;
            let variables = types.constants.get(PACKAGE_VARIABLES);
            file.file_path.rsplit('/').nth(1) == Some(dir)
                || types.package == name
                || variables.is_some_and(|names| names.contains_key(name))
        };
        self.files_in(&found.dir).is_empty() && !self.records.iter().any(is_named)
    }
}
