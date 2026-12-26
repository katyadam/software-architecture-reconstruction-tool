//! What the operands of an unresolved URL are bound to, as text.

use std::collections::BTreeMap;

use models::ir::ast::Expr;

use crate::pipeline::pass3::environment::file_env::Env;

/// Residual operand -> rendered binding at the call, e.g. `self._mds_url` -> `settings.mds_url`.
pub type OperandBindings = BTreeMap<String, String>;

/// Operands are read off the template, not the residual: residual text is
/// language-specific (Python drops `+`, f-strings keep `{var}`).
/// Literal-bound operands were resolved, so they are skipped.
pub(super) fn operand_bindings(template: &str, env: &Env) -> OperandBindings {
    template
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .map(|token| token.trim_end_matches(".value"))
        .filter_map(|token| match env.get(token)? {
            (_, Expr::Literal(_)) => None,
            (dtype, expr) => Some((token.to_string(), render_binding(token, dtype, expr))),
        })
        .collect()
}

/// `url` bound to itself -> `unresolved: str`; else the expression, plus type.
fn render_binding(name: &str, dtype: &Option<String>, expr: &Expr) -> String {
    let value = match expr {
        Expr::Var(v) if v == name => "unresolved".to_string(),
        e => render_expr(e),
    };
    match dtype {
        Some(t) => format!("{value}: {t}"),
        None => value,
    }
}

fn render_expr(expr: &Expr) -> String {
    match expr {
        Expr::Literal(s) => format!("{s:?}"),
        Expr::Var(v) => v.clone(),
        Expr::Concat(a, b) => format!("{} + {}", render_expr(a), render_expr(b)),
        Expr::StructLiteral { type_name, .. } => {
            format!("{}{{..}}", type_name.as_deref().unwrap_or_default())
        }
        Expr::Call {
            name,
            receiver,
            args,
        } => {
            let args: Vec<String> = args.iter().map(render_expr).collect();
            match receiver {
                Some(r) => format!("{}.{name}({})", render_expr(r), args.join(", ")),
                None => format!("{name}({})", args.join(", ")),
            }
        }
        Expr::Empty => "?".to_string(),
        Expr::Joined { vals } => vals.iter().map(render_expr).collect::<Vec<_>>().join(" | "),
        Expr::Attr { object, field } => format!("{}.{field}", render_expr(object)),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn operand_bindings_render_non_literal_operands() {
        let env: Env = HashMap::from([
            (
                "self._mds_url".to_string(),
                (
                    None,
                    Expr::Attr {
                        object: Box::new(Expr::Var("settings".to_string())),
                        field: "mds_url".to_string(),
                    },
                ),
            ),
            (
                "case_id".to_string(),
                (Some("str".to_string()), Expr::Var("case_id".to_string())),
            ),
            (
                "PREFIX".to_string(),
                (None, Expr::Literal("/v1".to_string())),
            ),
        ]);

        let bindings = operand_bindings("self._mds_url + PREFIX + \"/cases/\" + case_id", &env);

        assert_eq!(
            bindings,
            OperandBindings::from([
                ("case_id".to_string(), "unresolved: str".to_string()),
                ("self._mds_url".to_string(), "settings.mds_url".to_string()),
            ])
        );
    }
}
