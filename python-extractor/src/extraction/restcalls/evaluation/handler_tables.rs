//! Calls of a function that a table of the module holds: `handler = HANDLERS.get(key)`, then
//! `handler(message)`. Which entry runs is not known, so each counts.

use models::{
    ParsedCallable, Scope as Place,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{
    bindings::count_bindings, or_value::ENTRY_CALL, python::parser::parse_expression,
    util::named_operands,
};
use tree_sitter::Node;

use super::{
    helper_calls::{Binder, call},
    helpers::simple_name,
    names::Names,
    scope::{Scope, constant},
};
use crate::extraction::{
    entities::attributes::{changed_items, rebound},
    message_edges::expressions::parse,
    module::module_of,
};

impl<'a> Binder<'a> {
    /// What the call of `name`, a variable or the read of an entry itself, gives for each entry.
    pub(super) fn entry_calls(
        &mut self,
        name: &str,
        args: &[Expr],
        scope: &Scope<'a>,
    ) -> Option<Expr> {
        let function = scope.helper.or(self.function)?;
        let own = Scope {
            helper: Some(function),
            ..*scope
        };
        let read = match own.is_variable(name) {
            true => assigned_in(function, name, scope.file)?,
            false => name,
        };
        let table = table_read_by(read).filter(|table| !own.is_variable(table))?;
        let (file, entries) = self.names.entries(table, scope.file)?;
        let module = Scope::of_module(file);
        let calls = entries.iter().filter_map(|entry| {
            let helper = match entry {
                Expr::Var(name) => self.names.helper(name, None, &module),
                Expr::Attr { object, field } => self.names.helper(field, Some(object), &module),
                _ => None,
            }?;
            self.bound(helper, args, scope)
        });
        let calls = Vec::from_iter(calls);
        (!calls.is_empty()).then(|| call(ENTRY_CALL, calls))
    }
}

impl<'a> Names<'a> {
    /// The values in the dictionary that `reader` calls `name`, and the file that declares it.
    /// `None` if code changes it.
    fn entries(
        &self,
        name: &str,
        reader: &'a TypedFileRecord,
    ) -> Option<(&'a TypedFileRecord, Vec<Expr>)> {
        let own = constant(reader, name).map(|_| (reader, name));
        let imported = || {
            self.imported(name, reader)
                .map(|(file, _, name)| (file, name))
        };
        let (file, name) = own.or_else(imported)?;
        let (code, tree) = parse(constant(file, name)?)?;
        let entries = named_operands(inner(tree.root_node())?).into_iter();
        let values = entries.filter_map(|entry| entry.child_by_field_name("value"));
        let values = values.filter_map(|value| parse_expression(&code[value.byte_range()]));

        let is_user = |user: &TypedFileRecord| {
            let mut origins = user.imports.iter();
            std::ptr::eq(user, file)
                || origins.any(|import| {
                    let origin = self.modules.origin_of(import, user);
                    origin.is_some_and(|(origin, _)| std::ptr::eq(origin, file))
                })
        };
        let changed = changed_items(name);
        let mut changing = self.files.iter();
        let is_changed =
            changing.any(|user| user.declared_types.assigned.contains(&changed) && is_user(user));
        let is_fixed = count_bindings(&module_of(file)?.ast.statements, name) == 1
            && !file.declared_types.assigned.contains(&rebound(name))
            && !is_changed;
        is_fixed.then(|| (file, values.collect()))
    }
}

/// The source of what `function` of `file` assigns to the variable `name`, if that is sure.
fn assigned_in<'f>(
    function: &ParsedCallable,
    name: &str,
    file: &'f TypedFileRecord,
) -> Option<&'f str> {
    let own = format!("{}(", simple_name(&function.metadata));
    let is_own = |scope: &Place| matches!(scope, Place::Function(f) if f.starts_with(&own));
    let assigned = file.assignments.iter();
    let mut assigned = assigned.filter(|(key, _)| key.variable_name == name && is_own(&key.scope));
    let (_, assignment) = assigned.next()?;
    let is_passed = function.metadata.parameters.iter().any(|p| p.name == name);
    let is_sure = !is_passed
        && count_bindings(&function.ast.statements, name) == 1
        && assigned.next().is_none();
    is_sure.then_some(&assignment.value)
}

/// The `T` of `T[key]` and `T.get(key)`.
fn table_read_by(source: &str) -> Option<&str> {
    let end = source.find(|c: char| !c.is_alphanumeric() && c != '_')?;
    let table = &source[..end];
    let (code, tree) = parse(source)?;
    let read = inner(tree.root_node())?;
    let is = |field: &str, text: &str| {
        let part = read.child_by_field_name(field);
        part.is_some_and(|part| &code[part.byte_range()] == text)
    };
    (is("value", table) || is("function", &format!("{table}.get"))).then_some(table)
}

/// The expression in the parentheses that `parse` adds.
fn inner(root: Node) -> Option<Node> {
    named_operands(root.named_child(0)?.named_child(0)?).pop()
}
