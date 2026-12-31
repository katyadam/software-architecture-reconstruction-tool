//! Values that can be one of several, and whether a value is a text.

use models::ir::ast::Expr;

use crate::strings::joined_text;

/// Most nodes and bytes of text a joined value or a `+` can have: each branch that extends a
/// variable doubles its value.
const MAX_JOINED_NODES: usize = 10_000;

/// Both values; only `b`, the one without the branch, if they are too large.
pub(super) fn joined(a: &Expr, b: &Expr) -> Expr {
    let mut left = MAX_JOINED_NODES;
    if fits(a, &mut left) && fits(b, &mut left) {
        Expr::Joined {
            vals: vec![a.clone(), b.clone()],
        }
    } else {
        b.clone()
    }
}

/// `left + right`, its end unknown if it is too large: each `b = a + a` doubles it.
pub(super) fn concat(left: Expr, right: Expr) -> Expr {
    let mut nodes = MAX_JOINED_NODES;
    let is_small = fits(&left, &mut nodes) && fits(&right, &mut nodes);
    let right = if is_small { right } else { Expr::Empty };
    Expr::Concat(Box::new(left), Box::new(right))
}

/// `left + right`, as one text if both are known.
pub(crate) fn plus(left: Expr, right: Expr) -> Expr {
    match (&left, &right) {
        (Expr::Literal(l), Expr::Literal(r)) => text(l, r),
        _ => concat(left, right),
    }
}

/// The texts `left` and `right` as one, unknown if it is too long.
pub(crate) fn text(left: &str, right: &str) -> Expr {
    joined_text(left, right).map_or(Expr::Empty, Expr::Literal)
}

/// Takes the nodes and texts of `expr` from `left`; false once none are left.
fn fits(expr: &Expr, left: &mut usize) -> bool {
    if *left == 0 {
        return false;
    }
    *left -= 1;
    match expr {
        Expr::Literal(text) => {
            let rest = left.checked_sub(text.len());
            *left = rest.unwrap_or(0);
            rest.is_some()
        }
        Expr::Concat(a, b) => fits(a, left) && fits(b, left),
        Expr::Joined { vals } => vals.iter().all(|value| fits(value, left)),
        _ => true,
    }
}

/// Most texts that one `+` can give, like the URLs of one call.
const MAX_CONCATS: usize = 256;

/// `left + right` for each value of a joined side; `None` if none is or they are too many.
pub(crate) fn each_concat(left: &Expr, right: &Expr) -> Option<Expr> {
    if !matches!(
        (left, right),
        (Expr::Joined { .. }, _) | (_, Expr::Joined { .. })
    ) {
        return None;
    }
    let (left, right) = (leaves(left), leaves(right));
    if left.len() * right.len() > MAX_CONCATS {
        return None;
    }
    let vals = left
        .iter()
        .flat_map(|l| right.iter().map(move |r| plus((*l).clone(), (*r).clone())))
        .collect();
    Some(Expr::Joined { vals })
}

/// The values in `value`, each once.
pub fn leaves(value: &Expr) -> Vec<&Expr> {
    let mut found = Vec::new();
    add_leaves(value, &mut found);
    found
}

fn add_leaves<'a>(value: &'a Expr, found: &mut Vec<&'a Expr>) {
    match value {
        Expr::Joined { vals } => vals.iter().for_each(|value| add_leaves(value, found)),
        leaf if !found.contains(&leaf) => found.push(leaf),
        _ => {}
    }
}

/// One of `vals`, each once: helpers that call helpers would multiply them.
pub(crate) fn one_of(vals: Vec<Expr>) -> Option<Expr> {
    let mut vals = distinct(vals);
    match vals.len() {
        0 | 1 => vals.pop(),
        _ => Some(Expr::Joined { vals }),
    }
}

/// `vals` and the values in them, each once.
pub(super) fn distinct(vals: Vec<Expr>) -> Vec<Expr> {
    leaves(&Expr::Joined { vals })
        .into_iter()
        .cloned()
        .collect()
}

/// Is `value` the `None` of Python? It is no text, but known, unlike `Expr::Empty`.
pub fn is_none(value: &Expr) -> bool {
    matches!(value, Expr::Literal(text) if text == "None")
}

/// Can `value` be part of a text? An early `return ""` or `return null` can't.
pub fn has_text(value: &Expr) -> bool {
    match value {
        Expr::Empty => false,
        Expr::Literal(text) => !matches!(text.as_str(), "" | "None" | "nil"),
        Expr::Joined { vals } => vals.iter().any(has_text),
        _ => true,
    }
}

pub(super) fn is_empty_text(value: &Expr) -> bool {
    matches!(value, Expr::Literal(text) if text.is_empty())
}

/// Are the texts in `values` paths, and at least one of them empty? `beta/x` can start with a host.
pub(super) fn are_optional_paths<'a>(values: impl Iterator<Item = &'a Expr>) -> bool {
    let texts: Vec<&Expr> = values.flat_map(leaves).collect();
    let is_path = |value: &&Expr| start(value).starts_with('/');
    let mut known = texts.iter().filter(|value| has_text(value)).peekable();
    texts.iter().any(|value| is_empty_text(value)) && known.peek().is_some() && known.all(is_path)
}

/// The text that `value` starts with, as far as it is known.
fn start(value: &Expr) -> &str {
    match value {
        Expr::Literal(text) => text,
        Expr::Concat(left, _) => start(left),
        _ => "",
    }
}
