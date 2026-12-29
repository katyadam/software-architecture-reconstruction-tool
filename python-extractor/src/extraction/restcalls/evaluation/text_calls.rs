//! Calls of the methods of texts in the URL of a call.

use models::ir::ast::Expr;
use statix::text_calls::TEXT_CALL;

/// Methods of texts that are no helper of the source. The evaluator knows if the object is a text.
const METHODS: [&str; 4] = ["format", "replace", "join", "removesuffix"];

/// `expr`, whose helper calls are bound, with the calls of `METHODS` marked: they reach no method
/// of the source that has the same name.
pub(crate) fn as_text_calls(expr: Expr) -> Expr {
    match expr {
        Expr::Concat(left, right) => Expr::Concat(
            Box::new(as_text_calls(*left)),
            Box::new(as_text_calls(*right)),
        ),
        Expr::Call {
            name,
            receiver,
            args,
        } => Expr::Call {
            name: match receiver.is_some() && METHODS.contains(&name.as_str()) {
                true => format!("{TEXT_CALL}{name}"),
                false => name,
            },
            receiver: receiver.map(|object| Box::new(as_text_calls(*object))),
            args: args.into_iter().map(as_text_calls).collect(),
        },
        Expr::StructLiteral { type_name, fields } => Expr::StructLiteral {
            type_name,
            fields: fields
                .into_iter()
                .map(|(name, value)| (name, as_text_calls(value)))
                .collect(),
        },
        other => other,
    }
}
