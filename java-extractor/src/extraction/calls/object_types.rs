//! The types that the objects and arguments of a call are declared with, where its names are read.

use models::{
    AssignmentKey, Callable, Scope,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};

use super::{targets::class_of, type_inference::find_invoked_type};

/// The type that the variable or field `object` is declared with, as written; `Some(None)` if
/// `caller` sees no such declaration, `None` if it has one without a known type.
pub(super) fn declared_type(
    object: &str,
    caller: &Callable,
    file: &TypedFileRecord,
) -> Option<Option<String>> {
    if let Some(parameter) = caller.parameters.iter().find(|p| p.name == object) {
        return parameter.datatype.clone().map(Some);
    }
    let bound = file.declared_types.bound.get(&caller.hash);
    let is_local = bound.is_some_and(|names| names.contains(object));
    let name = object.strip_prefix("this.").unwrap_or(object);
    if !is_local {
        let class = Some(class_of(caller).to_string());
        return Some(find_invoked_type(name, &None, &class, &file.assignments));
    }
    // The assignments know only the first of two variables of that name.
    let mut methods = file.callables.iter();
    let method = methods.find(|m| m.metadata.hash == caller.hash)?;
    let mut types = Vec::new();
    declared_types(name, &method.ast.statements, &mut types);
    if types.windows(2).any(|pair| pair[0] != pair[1]) {
        return None;
    }
    let written = find_invoked_type(name, &Some(caller.name.clone()), &None, &file.assignments)?;
    match written.as_str() {
        "var" => made_type(name, caller, file).map(Some),
        _ => Some(Some(written)),
    }
}

fn declared_types<'s>(variable: &str, stmts: &'s [Stmt], found: &mut Vec<&'s Option<String>>) {
    for stmt in stmts {
        match stmt {
            Stmt::Declaration { name, dtype, .. } if name == variable => found.push(dtype),
            Stmt::If {
                then_branch: first,
                else_branch,
                ..
            } => {
                declared_types(variable, first, found);
                declared_types(variable, else_branch.as_deref().unwrap_or_default(), found);
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                declared_types(variable, try_branch, found);
                declared_types(variable, catch_branch, found);
            }
            _ => {}
        }
    }
}

/// `Settings` for `var name = new Settings()`.
fn made_type(name: &str, caller: &Callable, file: &TypedFileRecord) -> Option<String> {
    let key = AssignmentKey {
        scope: Scope::Function(caller.name.clone()),
        variable_name: name.to_string(),
    };
    let value = file.assignments.get(&key)?.value.trim();
    let (made, arguments) = value.strip_prefix("new ")?.split_once('(')?;
    // Not `new T().build()`, nor an anonymous class, which can have the called method itself.
    let mut depth = 1;
    let end = arguments.find(|c| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth == 0
    })?;
    (end + 1 == arguments.len()).then(|| made.trim().to_string())
}

/// The type of an argument, if it is sure. A literal has lost its quotes, so `5` can be a text.
pub(super) fn argument_type(
    argument: &Expr,
    caller: &Callable,
    file: &TypedFileRecord,
) -> Option<String> {
    let is_text = match argument {
        Expr::Literal(text) => {
            let is_word = text.chars().count() > 1 && !matches!(text.as_str(), "true" | "false");
            is_word && !text.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '\\'))
        }
        Expr::Concat(left, right) => [left, right]
            .iter()
            .any(|side| argument_type(side, caller, file).as_deref() == Some("String")),
        Expr::Var(name) => return declared_type(name, caller, file)?,
        _ => false,
    };
    is_text.then(|| "String".to_string())
}
