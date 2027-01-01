//! What a call runs: the type whose method it is, or the package of a function.

use models::{Namespace, ParsedCallable, source_code::SourceSpan};

use super::project::{Place, Project};
use super::types::Struct;
use crate::extraction::shared::package_path;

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
        let types = self.with_embedded(self.any_type_of(operand)?);
        for holder in &types {
            if self.method(holder, name).is_some() {
                return Some(holder.clone());
            }
            let mut members = self.members(holder).into_iter();
            let has_field = |at: usize| {
                let types = &self.records[at].declared_types.constants;
                types[&holder.name].contains_key(name)
            };
            if members.any(|(_, member)| member.split('(').next() == Some(name))
                || self.declaration(holder).is_some_and(has_field)
            {
                return None;
            }
        }
        let is_known = |t: &Struct| self.declaration(t).is_some() || self.is_library(t);
        types.iter().all(is_known).then(|| types.last().cloned())?
    }

    /// Is `found` a type of a library that no type of the project can stand for? An import that
    /// ends like a package of the project can mean that one.
    fn is_library(&self, found: &Struct) -> bool {
        let last = |path: &str| path.rsplit('/').next().map(str::to_string);
        let mut dirs = self
            .records
            .iter()
            .map(|file| package_path(&file.file_path));
        found.is_concrete && !dirs.any(|dir| last(&dir) == last(&found.dir))
    }
}
