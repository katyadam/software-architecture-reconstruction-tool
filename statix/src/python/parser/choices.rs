//! `a if c else b`, and `if a is None: a = b`.

use models::ir::ast::{Expr, Stmt};
use tree_sitter::Node;

use super::parse_expression;
use crate::{
    error::ParseError,
    or_value::{IF_CALL, OR_CALL},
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
    let (test, first) = (words(condition, source), words(value, source));
    let is_set = test == first || test == format!("{first} is not None");
    let (name, sides) = match (is_set, is_unset(&test, &words(other, source))) {
        (true, _) => (OR_CALL, [value, other]),
        (_, true) => (OR_CALL, [other, value]),
        _ => (IF_CALL, [value, other]),
    };
    let sides = sides.into_iter().map(|side| read(side, source));
    Ok(call(name, sides.collect::<Result<_, _>>()?))
}

/// `branch`, that of `if a is None`, where `a = b` is `a = a or b`: a known `a` stays.
pub(super) fn keep_known(condition: Node, source: &str, branch: &mut [Stmt]) {
    let test = words(condition, source);
    let set = branch.iter_mut().find_map(|stmt| match stmt {
        Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value } => {
            is_unset(&test, name).then_some((name, value))
        }
        _ => None,
    });
    if let Some((name, value)) = set
        && let Some(old) = parse_expression(name)
    {
        *value = call(OR_CALL, vec![old, std::mem::take(value)]);
    }
}

/// Does the condition `test` ask whether `name` has no value?
fn is_unset(test: &str, name: &str) -> bool {
    test == format!("not {name}") || test == format!("{name} is None")
}

fn words(node: Node, source: &str) -> String {
    let words = source[node.byte_range()].split_whitespace();
    words.collect::<Vec<_>>().join(" ")
}

fn call(name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call {
        name: name.to_string(),
        receiver: None,
        args,
    }
}
