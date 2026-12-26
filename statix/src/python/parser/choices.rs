//! `a if c else b`, and the condition of `if a is None: a = b`.

use models::ir::ast::{Expr, Stmt};
use tree_sitter::Node;

use super::parse_expression;
use crate::{
    error::ParseError,
    or_value::{IF_CALL, OR_CALL, UNSET_CALL},
    util::named_operands,
};

/// `a if c else b`, like `a or b` if the condition asks for `a` itself, also as `b if not a else
/// a`. `read`: reads a side.
pub(super) fn parse_choice(
    node: Node,
    source: &str,
    read: fn(Node, &str) -> Result<Expr, ParseError>,
) -> Result<Expr, ParseError> {
    let [value, condition, other] = named_operands(node)[..] else {
        return Ok(Expr::Empty);
    };
    let test = words(condition, source);
    let (first, last) = (words(value, source), words(other, source));
    let is_not_none = test == format!("{first} is not None");
    let (name, none, sides) = match unset_test(&test, &last) {
        Some(none) => (OR_CALL, none, [other, value]),
        None if is_not_none || test == first => (OR_CALL, none_if(is_not_none), [value, other]),
        None => (IF_CALL, None, [value, other]),
    };
    let sides = sides.into_iter().map(|side| read(side, source));
    Ok(Expr::Call {
        name: name.to_string(),
        receiver: none.map(Box::new),
        args: sides.collect::<Result<_, _>>()?,
    })
}

/// The condition of `if a is None` and `if not a`, where `branch` sets `a`: a known `a` stays.
pub(super) fn unset_condition(condition: Node, source: &str, branch: &[Stmt]) -> Option<Expr> {
    let test = words(condition, source);
    branch.iter().find_map(|stmt| match stmt {
        Stmt::Declaration { name, .. } | Stmt::Assignment { name, .. } => Some(Expr::Call {
            name: UNSET_CALL.to_string(),
            receiver: unset_test(&test, name)?.map(Box::new),
            args: vec![parse_expression(name)?],
        }),
        _ => None,
    })
}

/// If the condition `test` asks whether `name` has no value: `None` if only that counts.
fn unset_test(test: &str, name: &str) -> Option<Option<Expr>> {
    let is_none = test == format!("{name} is None");
    (is_none || test == format!("not {name}")).then(|| none_if(is_none))
}

fn none_if(is_none: bool) -> Option<Expr> {
    is_none.then(|| Expr::Literal("None".to_string()))
}

fn words(node: Node, source: &str) -> String {
    let words = source[node.byte_range()].split_whitespace();
    words.collect::<Vec<_>>().join(" ")
}
