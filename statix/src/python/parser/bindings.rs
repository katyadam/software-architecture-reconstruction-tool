//! Which names a statement binds, and to what.

use std::collections::HashSet;

use models::ir::ast::{Expr, Stmt};
use tree_sitter::Node;

use super::parse_expr;
use crate::{
    error::ParseError,
    python::blocks::keeps_old_value,
    symbolic::is_own_field,
    util::{named_operands, node_field_text, node_text},
};

pub(super) fn parse_assignment(
    inner: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = Vec::new();
    let name = node_field_text(inner, "left", source)?;

    // This is really weird Python thing:
    // a = 5
    // a: int
    // This means |a| gets 5 and in the next line gets datatype int, but still remains 5
    // Tree-sitter takes declaration as assignment without RHS
    if let Some(right_node) = inner.child_by_field_name("right") {
        let value = parse_expr(right_node, source)?;
        let targets = unpacked_names(inner, source);
        // `a = b = x` and `a, o.b = x`: only the whole left side has a value.
        if right_node.kind() == "assignment" {
            stmts.extend(unread(right_node, source));
        } else if targets.is_empty() && left_is_pattern(inner) {
            stmts.extend(unread(inner, source));
        }
        if keeps_old_value(inner, &value, source) {
            stmts.push(Stmt::Unread(name.clone()));
            stmts.push(Stmt::Replay {
                name: name.clone(),
                value,
            });
        } else {
            stmts.push(bind(name.clone(), value, scope_vars));
        }
        for (at, target) in targets.into_iter().enumerate() {
            let element = Expr::Attr {
                object: Box::new(Expr::Var(name.clone())),
                field: at.to_string(),
            };
            stmts.push(bind(target, element, scope_vars));
        }
    } else {
        stmts.push(Stmt::Declaration {
            name,
            dtype: None,
            value: Expr::Empty,
        });
    }
    Ok(stmts)
}

/// Is the value known that a statement gives to its names?
pub(super) fn is_read(stmt: Node) -> bool {
    stmt.named_child(0)
        .is_none_or(|inner| inner.kind() != "augmented_assignment")
}

/// The names that code below `node` binds, without a value.
pub(super) fn unread(node: Node, source: &str) -> Vec<Stmt> {
    let names = bound_names(node, false, source).into_iter();
    names.map(Stmt::Unread).collect()
}

/// The names that code below `node` binds, not that of nested functions and classes.
/// `is_target`: `node` itself is what gets a value.
pub(crate) fn bound_names(node: Node, is_target: bool, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut pending = vec![(node, is_target)];
    while let Some((node, is_target)) = pending.pop() {
        match node.kind() {
            "identifier" if is_target => names.extend(node_text(node, source)),
            "function_definition" | "class_definition" => {}
            // `a.b = 1` and `a[0] = 1` bind no name.
            "attribute" | "subscript" => {}
            kind => {
                let target = match kind {
                    "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause" => {
                        node.child_by_field_name("left")
                    }
                    "lambda" => node.child_by_field_name("parameters"),
                    _ => None,
                };
                let children = named_operands(node).into_iter();
                pending.extend(children.map(|n| (n, is_target || Some(n) == target)));
            }
        }
    }
    names
}

/// Names bound by `with a() as x, b() as y:`. Tuple targets are skipped.
pub(super) fn with_aliases(with_stmt: Node, source: &str) -> Result<Vec<String>, ParseError> {
    let mut names = Vec::new();
    let mut cursor = with_stmt.walk();
    for clause in with_stmt.named_children(&mut cursor) {
        let mut items = clause.walk();
        for item in clause.named_children(&mut items) {
            let alias = item
                .child_by_field_name("value")
                .filter(|v| v.kind() == "as_pattern")
                .and_then(|v| v.child_by_field_name("alias"));
            if let Some(alias) = alias {
                let name = node_text(alias, source)?;
                if name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    names.push(name);
                }
            }
        }
    }
    Ok(names)
}

fn left_is_pattern(assignment: Node) -> bool {
    assignment
        .child_by_field_name("left")
        .is_some_and(|left| left.kind().contains("pattern"))
}

/// Names and own attributes that `a, self.b = ..` binds, by position. Empty unless every target is
/// one of those.
fn unpacked_names(assignment: Node, source: &str) -> Vec<String> {
    let left = assignment
        .child_by_field_name("left")
        .filter(|left| matches!(left.kind(), "pattern_list" | "tuple_pattern"));
    let Some(left) = left else {
        return vec![];
    };
    let names: Option<Vec<String>> = named_operands(left)
        .into_iter()
        .map(|n| {
            node_text(n, source).ok().filter(|name| {
                n.kind() == "identifier"
                    || n.kind() == "attribute"
                        && is_own_field(name)
                        && name.matches('.').count() == 1
            })
        })
        .collect();
    names.unwrap_or_default()
}

/// Binds `name` to an unknown value, so reading it later does not fail evaluation.
pub(crate) fn bind_unknown(name: String, scope_vars: &mut HashSet<String>) -> Stmt {
    bind(name, Expr::Empty, scope_vars)
}

/// The first binding of a name declares it.
pub(crate) fn bind(name: String, value: Expr, scope_vars: &mut HashSet<String>) -> Stmt {
    if scope_vars.insert(name.clone()) {
        Stmt::Declaration {
            name,
            dtype: None,
            value,
        }
    } else {
        Stmt::Assignment { name, value }
    }
}
