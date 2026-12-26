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
            return args.first().filter(|_| is_method).cloned();
        }
        Expr::Attr { object, field } => match object.as_ref() {
            Expr::Var(class) => named_in(&format!("{class}.{field}")),
            _ => None,
        },
        _ => None,
    };
    let method = method.or_else(|| named_in(&at.constant(expr)?))?;
    Some(Expr::Literal(method.as_str().to_string()))
}

/// Does `helper` give a method that its arguments or its object can decide on? Which one a call
/// gets is not known.
pub(super) fn is_choice(helper: &ParsedCallable) -> bool {
    let is_branch = |stmt: &Stmt| matches!(stmt, Stmt::If { .. } | Stmt::TryCatch { .. });
    helper.metadata.return_type.as_deref().is_some_and(is_type)
        && helper.ast.statements.iter().any(is_branch)
}
