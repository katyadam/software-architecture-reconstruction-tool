//! Calls that no extractor bound to what they run.

use models::ir::ast::Expr;

/// Library methods whose result is their object, as far as a URL goes: the evaluator takes it
/// for every unknown method.
pub const KEEPS_TEXT: &[&str] = &["strip", "rstrip", "lstrip", "trim", "toString"];

/// Name for a call that runs no known method: the evaluator would take another one of its name.
pub const UNSURE_CALL: &str = "$unsure";

/// `expr` where only the calls count that an extractor bound: for the others the evaluator takes
/// any method of the name, or their object.
pub fn only_bound(expr: &Expr) -> Expr {
    let all = |values: &[Expr]| values.iter().map(only_bound).collect();
    let boxed = |value: &Expr| Box::new(only_bound(value));
    match expr {
        Expr::Concat(left, right) => Expr::Concat(boxed(left), boxed(right)),
        Expr::Call {
            name,
            receiver,
            args,
        } => {
            let is_bound = name.starts_with('$') && name != UNSURE_CALL;
            if !is_bound && !KEEPS_TEXT.contains(&name.as_str()) {
                return Expr::Empty;
            }
            Expr::Call {
                name: name.clone(),
                receiver: receiver.as_deref().map(boxed),
                args: all(args),
            }
        }
        Expr::StructLiteral { type_name, fields } => {
            let fields = fields.iter();
            let fields = fields.map(|(name, value)| (name.clone(), only_bound(value)));
            Expr::StructLiteral {
                type_name: type_name.clone(),
                fields: fields.collect(),
            }
        }
        Expr::Joined { vals } => Expr::Joined { vals: all(vals) },
        other => other.clone(),
    }
}
