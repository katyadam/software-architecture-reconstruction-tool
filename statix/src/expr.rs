use models::{Parameter, ir::ast::Expr};

use crate::{strings::unquote, symbolic::is_none};

/// Callee name of a concatenation whose operands may be unknown, unlike in `Expr::Concat`.
/// No source identifier starts with `$` by convention.
pub const CONCAT_CALL: &str = "$concat";

pub fn concat_call(args: Vec<Expr>) -> Expr {
    Expr::Call {
        name: CONCAT_CALL.to_string(),
        receiver: None,
        args,
    }
}

/// Is `expr` made of texts: a literal, a concatenation or a choice?
pub fn is_text(expr: &Expr) -> bool {
    match expr {
        Expr::Call { name, .. } => name == CONCAT_CALL,
        expr => matches!(expr, Expr::Literal(_) | Expr::Joined { .. }),
    }
}

/// Classify a parameter's default value as a simple literal or a complex expression.
///
/// Simple defaults (quoted strings, integers, floats, `True`/`False`/`None`) are
/// safe to use as symbolic values in URI resolution. Quoted strings have their
/// surrounding quotes stripped so `initial_value = "\"aaaa\""` becomes
/// `Expr::Literal("aaaa")`, not `Expr::Literal("\"aaaa\"")`.
///
/// Complex expressions — function calls (`Path(...)`), constructors (`Settings()`),
/// method calls (`api_integration.global_depends()`), lists, dicts — are runtime
/// values that carry no useful static fragment. They are kept as `Expr::Var` so
/// that template placeholders like `{job_id}` remain unresolved in the output URI.
pub(crate) fn param_default_expr(param: &Parameter) -> Expr {
    let Some(raw) = &param.initial_value else {
        return Expr::Var(param.name.clone());
    };
    let s = raw.trim();

    // Quoted string — strip surrounding quotes.
    if s.len() >= 2 {
        let first = s.chars().next().unwrap();
        let last = s.chars().last().unwrap();
        if (first == '"' && last == '"') || (first == '\'' && last == '\'') {
            return Expr::Literal(s[1..s.len() - 1].to_string());
        }
    }

    // Boolean / None keywords.
    if matches!(s, "True" | "False" | "None") {
        return Expr::Literal(s.to_string());
    }

    // Numeric literal.
    if s.parse::<f64>().is_ok() {
        return Expr::Literal(s.to_string());
    }

    // Everything else (function calls, constructors, attribute expressions, …)
    // is treated as a runtime value.
    Expr::Var(param.name.clone())
}

/// The default of `param` if it is a string literal. Not "true" or "false": the text is true as a
/// condition, `join` would decide on it.
pub fn text_default(param: &Parameter) -> Option<String> {
    let text = unquote(param.initial_value.as_deref()?.trim())?;
    (!matches!(text.to_lowercase().as_str(), "true" | "false")).then(|| text.to_string())
}

/// Decide the datatype of a string-concatenation result.
/// If either operand is typed `String`, the result is `String`.
pub(crate) fn concat_datatype(left: &Option<String>, right: &Option<String>) -> Option<String> {
    if *left == Some("String".to_string()) || *right == Some("String".to_string()) {
        return Some("String".to_string());
    }
    left.clone()
}

/// Flatten a nested `Expr::Attr` chain to a dot-separated key string.
/// `Attr(Attr(Var("a"), "b"), "c")` -> `"a.b.c"`.
pub fn flatten_attr_to_dot_key(object: &Expr, field: &str) -> String {
    match object {
        Expr::Var(name) => format!("{}.{}", name, field),
        Expr::Attr {
            object: inner_obj,
            field: inner_field,
        } => {
            let base = flatten_attr_to_dot_key(inner_obj, inner_field);
            format!("{}.{}", base, field)
        }
        _ => field.to_string(),
    }
}

/// The literals among `vals`, also in joined values inside them, each once. `None` is no text.
pub fn literals(vals: &[Expr]) -> Vec<String> {
    let mut found = Vec::new();
    for val in vals {
        let more = match val {
            value if is_none(value) => vec![],
            Expr::Literal(text) => vec![text.clone()],
            Expr::Joined { vals } => literals(vals),
            _ => vec![],
        };
        for text in more {
            if !found.contains(&text) {
                found.push(text);
            }
        }
    }
    found
}
