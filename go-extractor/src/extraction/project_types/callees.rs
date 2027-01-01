//! What a call runs: the type whose method it is, or the package of a function.

use std::path::Path;

use models::{Namespace, ParsedCallable, ir::project::TypedFileRecord, source_code::SourceSpan};

use super::project::{Place, Project};
use super::types::Struct;
use crate::extraction::{imports::default_alias, shared::package_path};

impl Struct {
    /// What declares `callable`; a function has the empty name.
    pub(in crate::extraction) fn of(callable: &ParsedCallable) -> Self {
        let name = match &callable.metadata.namespace {
            Namespace::Class(name) => name.clone(),
            _ => String::new(),
        };
        Self::in_package(package_path(&callable.metadata.file_path), name)
    }
}

impl<'a> Project<'a> {
    /// What declares the function or method that the call at `span` of a file runs. `None` if that
    /// is not sure: an interface, for which several types can stand, or an unknown receiver.
    pub(in crate::extraction) fn declaring(
        &'a self,
        at: usize,
        span: &SourceSpan,
    ) -> Option<Struct> {
        let file = self.source(at)?;
        let (start, end) = (span.start_byte as usize, span.end_byte as usize);
        let node = file
            .tree
            .root_node()
            .descendant_for_byte_range(start, end)?;
        let callee = Place { node, file }.field("function")?;
        if let Some(function) = self.function(callee) {
            return Some(Struct::in_package(function.file.dir(), String::new()));
        }
        let (operand, name) = (callee.field("operand")?, callee.field("field")?.text());
        if self.is_import(operand) {
            let found = self.named_type(&format!("*{}", callee.text()), file)?;
            return self.is_library(&found).then_some(found);
        }
        self.has_variants.set(false);
        let types = self.with_embedded(self.any_type_of(operand)?);
        for holder in &types {
            let declaration = self.declaration(holder);
            if self.has_variants.get() || self.has_alias(holder, name) {
                return None;
            }
            if self.method(holder, name).is_some() {
                return Some(holder.clone());
            }
            let fields = |at: usize| &self.records[at].declared_types.constants[&holder.name];
            let mut members = self.members(holder).into_iter();
            if members.any(|(_, member)| member.split('(').next() == Some(name))
                || declaration.is_some_and(|at| fields(at).contains_key(name))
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
        let files = || {
            self.files_in(&holder.dir)
                .iter()
                .map(|at| self.records[*at])
        };
        let methods = files().flat_map(|file| &file.callables);
        let mut methods = methods.filter(|method| method.metadata.name == name);
        methods.any(|method| match &method.metadata.namespace {
            Namespace::Class(own) => {
                !files().any(|file| file.declared_types.members.contains_key(own))
            }
            _ => false,
        })
    }

    /// Is `found` a type of a library that no type of the project can stand for? An import that
    /// ends like a package of the project can mean that one.
    fn is_library(&self, found: &Struct) -> bool {
        let name = default_alias(&found.dir);
        let is_named = |file: &&TypedFileRecord| {
            Path::new(&package_path(&file.file_path)).ends_with(name)
                || file.declared_types.package == name
        };
        found.is_concrete && !self.records.iter().any(is_named)
    }
}
