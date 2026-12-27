//! The types that the objects and arguments of a call are declared with, where its names are read.

use models::{
    AssignmentKey, Callable, Scope,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::expr::CONCAT_CALL;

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
    let written = find_invoked_type(name, &Some(caller.name.clone()), &None, &file.assignments)?;
    match written.as_str() {
        "var" => made_type(name, caller, file).map(Some),
        _ => Some(Some(written)),
    }
}

/// `Settings` for `var name = new Settings()`.
fn made_type(name: &str, caller: &Callable, file: &TypedFileRecord) -> Option<String> {
    let key = AssignmentKey {
        scope: Scope::Function(caller.name.clone()),
        variable_name: name.to_string(),
    };
    let value = file.assignments.get(&key)?.value.trim();
    // An anonymous class can have the called method itself.
    let made = value.strip_prefix("new ").filter(|v| !v.ends_with('}'))?;
    Some(made.split('(').next()?.trim().to_string())
}

/// The type of an argument, if it is sure. A literal has lost its quotes, so `5` can be a text.
pub(super) fn argument_type(
    argument: &Expr,
    caller: &Callable,
    file: &TypedFileRecord,
) -> Option<String> {
    let is_text = match argument {
        Expr::Literal(text) => {
            let is_word = text.len() > 1 && !matches!(text.as_str(), "true" | "false");
            is_word && !text.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '\\'))
        }
        Expr::Concat(left, right) => [left, right]
            .iter()
            .any(|side| argument_type(side, caller, file).as_deref() == Some("String")),
        Expr::Call { name, .. } => name == CONCAT_CALL,
        Expr::Var(name) => return declared_type(name, caller, file)?,
        _ => false,
    };
    is_text.then(|| "String".to_string())
}
