//! Struct types of expressions.

use super::bindings::{Binding, binding};
use super::project::{Place, Project, Source};
use crate::extraction::{
    client_receivers::gives_builder,
    shared::{operands, walk_named},
    struct_types::PACKAGE_VARIABLES,
};

/// A type. Outside the project `dir` is the path of its package.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(in crate::extraction) struct Struct {
    pub(in crate::extraction) dir: String,
    pub(in crate::extraction) name: String,
}

impl<'a> Project<'a> {
    /// Whether `name` stands for an imported package where it is used.
    pub(in crate::extraction) fn is_import(&self, name: Place) -> bool {
        name.node.kind() == "identifier"
            && name.file.module_of(name.text()).is_some()
            && matches!(binding(name.node, &name.file.code), Binding::Outer)
    }

    /// The type that `datatype`, as written in `file`, names, or points to.
    pub(in crate::extraction) fn named_type(
        &self,
        datatype: &str,
        file: &Source,
    ) -> Option<Struct> {
        let is_pointer = datatype.starts_with('*');
        let datatype = datatype.trim_start_matches(['*', '&']);
        let (dir, name) = match datatype.split_once('.') {
            Some((alias, name)) => {
                let dir = self.imported_dir(alias, file.record);
                let dir = dir.or(file.module_of(alias).map(str::to_string));
                // A library type that is no pointer can be an interface.
                let is_open = |dir: &String| !is_pointer && self.files_in(dir).is_empty();
                self.note_unsure(|| dir.as_ref().is_none_or(is_open));
                (dir?, name)
            }
            None => (file.dir(), datatype),
        };
        let name = name.to_string();
        Some(Struct { dir, name })
    }

    /// Index of the file that declares a struct.
    pub(super) fn declaration(&self, wanted: &Struct) -> Option<usize> {
        let files = self.files_in(&wanted.dir).iter().copied();
        let mut files = files.filter(|at| {
            let types = &self.records[*at].declared_types.constants;
            wanted.name != PACKAGE_VARIABLES && types.contains_key(&wanted.name)
        });
        let found = files.next();
        self.note_unsure(|| files.next().is_some());
        found
    }

    pub(super) fn has_field(&self, holder: &Struct, name: &str) -> bool {
        let fields = |at: usize| &self.records[at].declared_types.constants[&holder.name];
        (self.declaration(holder)).is_some_and(|at| fields(at).contains_key(name))
    }

    /// The struct that `value` is, or points to.
    pub(in crate::extraction) fn type_of(&'a self, value: Place<'a>) -> Option<Struct> {
        let found = self.any_type_of(value)?;
        self.declaration(&found).map(|_| found)
    }

    /// The type of `value`, also one that is no struct or not of the project.
    pub(in crate::extraction) fn any_type_of(&'a self, value: Place<'a>) -> Option<Struct> {
        self.type_within(value, 16)
    }

    /// `budget`: most steps from one expression to the next.
    fn type_within(&'a self, value: Place<'a>, budget: usize) -> Option<Struct> {
        let budget = budget.checked_sub(1)?;
        let file = value.file;
        match value.node.kind() {
            "unary_expression" | "parenthesized_expression" => {
                let inner = operands(value.node).first().copied()?;
                self.type_within(value.at(inner), budget)
            }
            "composite_literal" => {
                let found = self.named_type(&format!("*{}", value.field("type")?.text()), file)?;
                self.note_unsure(|| self.is_library(&found) && self.holds_own(value, budget / 2));
                Some(found)
            }
            "call_expression" => self.returned_type(value, budget),
            "identifier" => match binding(value.node, &file.code) {
                Binding::Parameter { datatype, .. }
                | Binding::Closure { datatype }
                | Binding::Receiver { datatype } => {
                    self.named_type(value.at(datatype).text(), file)
                }
                Binding::Local {
                    datatype: Some(datatype),
                    ..
                } => self.named_type(value.at(datatype).text(), file),
                Binding::Item(..) => None,
                Binding::Local { value: known, .. } => self.type_within(value.at(known?), budget),
                Binding::Outer => self.type_of_variable(&file.dir(), value.text(), budget),
            },
            "selector_expression" => {
                let (operand, field) = (value.field("operand")?, value.field("field")?.text());
                if self.is_import(operand) {
                    let dir = self.imported_dir(operand.text(), file.record);
                    let own = dir.and_then(|dir| self.type_of_variable(&dir, field, budget));
                    return own.or_else(|| self.named_type(value.text(), file));
                }
                let types = self.with_embedded(self.type_within(operand, budget)?, field);
                let declared = types.iter().find_map(|holder| {
                    let at = self.declaration(holder)?;
                    let fields = &self.records[at].declared_types.constants[&holder.name];
                    self.named_type(fields.get(field)?, self.source(at)?)
                });
                declared.or_else(|| types.into_iter().skip(1).find(|t| t.name == field))
            }
            _ => None,
        }
    }

    /// Does `literal` hold a value whose type the project declares?
    fn holds_own(&'a self, literal: Place<'a>, budget: usize) -> bool {
        let mut found = false;
        // What cannot be told of a value, as in `Addr: join(host)`, is no doubt.
        let asked = self.is_unsure.replace(None);
        walk_named(literal.node, &mut |node| {
            // `cfg` of `cfg.Addr` is not in the literal.
            let parent = node.parent().map(|parent| parent.kind());
            if parent != Some("selector_expression") {
                let datatype = self.type_within(literal.at(node), budget);
                found |= datatype.is_some_and(|t| self.is_declared(&t));
            }
        });
        self.is_unsure.set(asked);
        found
    }

    fn returned_type(&'a self, call: Place<'a>, budget: usize) -> Option<Struct> {
        let callee = call.field("function")?;
        if callee.text() == "new" {
            let datatype = call.arguments().first().copied()?;
            return self.named_type(datatype.text(), call.file);
        }
        let Some(function) = self.function(callee) else {
            return self.result_of_method(callee, budget);
        };
        let result = function.field("result")?;
        // The first of several results: `(*Config, error)`.
        let datatype = match result.node.kind() {
            "parameter_list" => {
                let first = operands(result.node).first().copied()?;
                result.at(first.child_by_field_name("type").unwrap_or(first))
            }
            _ => result,
        };
        self.named_type(datatype.text(), datatype.file)
    }

    /// The type that a call of `callee`, a method or a function of a library, gives.
    fn result_of_method(&'a self, callee: Place<'a>, budget: usize) -> Option<Struct> {
        let (operand, name) = (callee.field("operand")?, callee.field("field")?.text());
        if self.is_import(operand) {
            // `resty.New()`: not the type, but it tells the package. `lo.Must(b)` can give a `b` of
            // the project. Few steps, so that arguments of arguments do not multiply.
            let is_known = |value: Place<'a>| match value.node.kind() {
                "nil" | "int_literal" | "interpreted_string_literal" => true,
                _ => (self.type_within(value, budget / 2)).is_some_and(|t| self.is_library(&t)),
            };
            let call = callee.at(callee.node.parent()?);
            self.note_unsure(|| !call.arguments().into_iter().all(is_known));
            return self.named_type(&format!("*{}()", callee.text()), callee.file);
        }
        let types = self.with_embedded(self.type_within(operand, budget)?, name);
        if let Some((at, method)) = types.iter().find_map(|t| self.method(t, name)) {
            let results = method.return_type.as_deref()?.trim_start_matches('(');
            // `(web *http.Client, err error)`
            let first = results.split([',', ')']).next()?;
            return self.named_type(first.split_whitespace().last()?, self.source(at)?);
        }
        types.into_iter().find(|holder| gives_builder(holder, name))
    }

    /// `start` and the types embedded in it, the nearest first, up to the one with `name`.
    pub(in crate::extraction) fn with_embedded(&'a self, start: Struct, name: &str) -> Vec<Struct> {
        let mut found = vec![start];
        let mut next = 0;
        while let Some(holder) = found.get(next).cloned() {
            next += 1;
            if self.method(&holder, name).is_some() || self.has_field(&holder, name) {
                break;
            }
            for (at, member) in self.members(&holder) {
                let embedded = self.source(at).and_then(|f| self.named_type(member, f));
                found.extend(embedded.filter(|t| !found.contains(t)));
            }
        }
        found
    }

    /// The embedded types and interface methods of a type, each with the index of its file.
    pub(in crate::extraction) fn members(&self, of: &Struct) -> Vec<(usize, &'a str)> {
        let files = self.files_in(&of.dir).iter().filter_map(|at| {
            let members = self.records[*at].declared_types.members.get(&of.name)?;
            Some(members.iter().map(|member| (*at, member.as_str())))
        });
        files.flatten().collect()
    }

    fn type_of_variable(&'a self, dir: &str, name: &str, budget: usize) -> Option<Struct> {
        let spec = self.package_variable(dir, name)?;
        match spec.field("type") {
            Some(datatype) => self.named_type(datatype.text(), spec.file),
            None => {
                let value = super::bindings::value(spec.node, name, &spec.file.code)?;
                self.type_within(spec.at(value), budget)
            }
        }
    }
}
