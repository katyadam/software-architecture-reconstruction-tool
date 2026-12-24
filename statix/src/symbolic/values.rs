//! Values that can be one of several, and whether a value is a text.

use models::ir::ast::Expr;

/// Most nodes a joined value can have: each branch that extends a variable doubles its value.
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

/// Takes the nodes of `expr` from `left`; false once none are left.
fn fits(expr: &Expr, left: &mut usize) -> bool {
    if *left == 0 {
        return false;
    }
    *left -= 1;
    match expr {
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
    let concat = |l: &Expr, r: &Expr| match (l, r) {
        (Expr::Literal(l), Expr::Literal(r)) => Expr::Literal(format!("{l}{r}")),
        (l, r) => Expr::Concat(Box::new(l.clone()), Box::new(r.clone())),
    };
    let vals = left
        .iter()
        .flat_map(|l| right.iter().map(move |r| concat(l, r)))
        .collect();
    Some(Expr::Joined { vals })
}

/// The values in `value`, each once.
pub fn leaves(value: &Expr) -> Vec<&Expr> {
    let Expr::Joined { vals } = value else {
        return vec![value];
    };
    let mut found = Vec::new();
    for leaf in vals.iter().flat_map(leaves) {
        if !found.contains(&leaf) {
            found.push(leaf);
        }
    }
    found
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
