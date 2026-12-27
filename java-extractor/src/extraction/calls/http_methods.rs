//! What gives the HTTP method of a call, where a value has to be sure: `HttpMethod.GET`, the
//! constants that hold it and `HttpMethod.valueOf(..)`.

use models::{
    HttpMethod, ParsedCallable,
    ir::ast::{Expr, Stmt},
};
use statix::strings::unquote;

use crate::extraction::restcalls::evaluation::service_lookup::ServiceLookups;

/// The method that `source` names: `HttpMethod.GET`, `HttpMethod.valueOf("GET")`.
pub(in crate::extraction) fn named_in(source: &str) -> Option<HttpMethod> {
    let (class, name) = source.trim().split_once("HttpMethod.")?;
    let text = name
        .strip_prefix("valueOf(")
        .and_then(|n| n.strip_suffix(')'));
    let name = text.map_or(Some(name), |text| unquote(text.trim()))?;
    let mut all = HttpMethod::ALL.into_iter();
    let is_type = class.is_empty() || class.ends_with('.') && !class.contains(['"', '(', ' ']);
    all.find(|method| is_type && method.as_str() == name)
}

/// Is `written` the type `HttpMethod`?
pub(in crate::extraction) fn is_type(written: &str) -> bool {
    written.rsplit('.').next() == Some("HttpMethod")
}

/// `expr` as the text of the method that it names, as code in the method of `at` sees it. `None`
/// if it names none.
pub(in crate::extraction) fn method_text(expr: &Expr, at: &ServiceLookups) -> Option<Expr> {
    let method = match expr {
        Expr::Call {
            name,
            receiver: Some(class),
            args,
        } if name == "valueOf" => {
            let is_method = matches!(class.as_ref(), Expr::Var(class) if is_type(class));
            let arg = args.first().filter(|_| is_method)?;
            return Some(at.constant(arg).map_or_else(|| arg.clone(), Expr::Literal));
        }
        Expr::Attr { object, field } => match object.as_ref() {
            Expr::Var(class) => named_in(&format!("{class}.{field}")),
            _ => None,
        },
        // An argument.
        Expr::Var(name) => named_in(name),
        _ => None,
    };
    let method = method.or_else(|| named_in(&at.constant(expr)?))?;
    Some(Expr::Literal(method.as_str().to_string()))
}

/// Does `helper` give a method that its arguments or its object can decide on? Which one a call
/// gets is not known. `or_text`: also the text of one.
pub(super) fn is_choice(helper: &ParsedCallable, or_text: bool) -> bool {
    let statements = &helper.ast.statements;
    let is_branch = |stmt: &Stmt| match stmt {
        Stmt::If { .. } | Stmt::TryCatch { .. } => true,
        Stmt::Declaration { value, .. } | Stmt::Assignment { value, .. } | Stmt::Return(value) => {
            matches!(value, Expr::Joined { .. })
        }
        _ => false,
    };
    statements.iter().any(is_branch)
        && (helper.metadata.return_type.as_deref().is_some_and(is_type)
            || or_text && has_text(statements))
}

/// Do `statements` read the text of a method: `return "GET";`?
fn has_text(statements: &[Stmt]) -> bool {
    let is_text = |value: &Expr| match value {
        Expr::Literal(text) => HttpMethod::ALL.iter().any(|method| method.as_str() == text),
        value => matches!(value, Expr::Joined { .. }),
    };
    statements.iter().any(|stmt| match stmt {
        Stmt::Declaration { value, .. } | Stmt::Assignment { value, .. } | Stmt::Return(value) => {
            is_text(value)
        }
        Stmt::If {
            then_branch: first,
            else_branch,
            ..
        } => has_text(first) || has_text(else_branch.as_deref().unwrap_or_default()),
        Stmt::TryCatch {
            try_branch,
            catch_branch,
        } => has_text(try_branch) || has_text(catch_branch),
        _ => false,
    })
}
