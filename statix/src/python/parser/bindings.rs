//! Which names a statement binds, and to what.

use std::collections::HashSet;

use models::ir::ast::{Expr, Stmt};
use tree_sitter::Node;

use super::{expressions::ENTERED, parse_callable_parameters, parse_expr};
use crate::{
    env_lookup::has_name_hole,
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

/// Names bound by `with a() as x, b() as y:`, and their values. Tuple targets are skipped.
pub(super) fn with_aliases(
    with_stmt: Node,
    source: &str,
) -> Result<Vec<(String, Expr)>, ParseError> {
    let mut names = Vec::new();
    let mut cursor = with_stmt.walk();
    for clause in with_stmt.named_children(&mut cursor) {
        let mut items = clause.walk();
        for item in clause.named_children(&mut items) {
            let pattern = item
                .child_by_field_name("value")
                .filter(|v| v.kind() == "as_pattern");
            let alias = pattern.and_then(|v| v.child_by_field_name("alias"));
            if let (Some(pattern), Some(alias)) = (pattern, alias) {
                let name = node_text(alias, source)?;
                if name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    names.push((name, entered(pattern, source)?));
                }
            }
        }
    }
    Ok(names)
}

/// What `x as name` in a `with` gives `name`.
fn entered(pattern: Node, source: &str) -> Result<Expr, ParseError> {
    let manager = named_operands(pattern)
        .first()
        .map_or(Ok(Expr::Empty), |manager| parse_expr(*manager, source))?;
    Ok(Expr::StructLiteral {
        type_name: Some(ENTERED.to_string()),
        fields: vec![(String::new(), manager)],
    })
}

/// What the functions in `definition`, one or a class, set the variables of the function around it to
/// with `nonlocal`: from there on each value is possible.
/// ponytail: one that is set again after the definition has only that value.
pub(super) fn set_by_nested(
    definition: Node,
    source: &str,
    scope_vars: &HashSet<String>,
) -> Vec<Stmt> {
    if !source[definition.byte_range()].contains("nonlocal ") {
        return vec![];
    }
    let set = functions_in(definition).into_iter();
    let set = set.flat_map(|function| set_nonlocal(function, source));
    let set = set.filter(|(name, _)| scope_vars.contains(name));
    set.map(|(name, value)| Stmt::If {
        condition: Expr::Empty,
        then_branch: vec![Stmt::Assignment { name, value }],
        else_branch: None,
    })
    .collect()
}

/// The variables from around `function` that it or a function in it sets. A value that is no
/// literal is unknown, as its names are those of that function.
fn set_nonlocal(function: Node, source: &str) -> Vec<(String, Expr)> {
    let text = |node: Node| source[node.byte_range()].to_string();
    let Some(body) = function.child_by_field_name("body") else {
        return vec![];
    };
    let (mut declared, mut set) = (HashSet::new(), Vec::new());
    let mut own = bound_names(body, false, source);
    let mut pending = vec![body];
    while let Some(node) = pending.pop() {
        let operands = named_operands(node);
        match node.kind() {
            "function_definition" => continue,
            "nonlocal_statement" => declared.extend(operands.iter().map(|name| text(*name))),
            "assignment" => {
                let left = node.child_by_field_name("left").map(text);
                let value = node
                    .child_by_field_name("right")
                    .map(|v| parse_expr(v, source));
                if let (Some(at), Some(Ok(Expr::Literal(value)))) = (
                    own.iter().position(|name| Some(name) == left.as_ref()),
                    value,
                ) && !has_name_hole(&value)
                {
                    set.push((own.swap_remove(at), Expr::Literal(value)));
                }
            }
            _ => {}
        }
        pending.extend(operands);
    }
    set.extend(own.into_iter().map(|name| (name, Expr::Empty)));
    let parameters = function.child_by_field_name("parameters");
    let parameters = parameters.map(|p| parse_callable_parameters(p, source));
    let mut hidden: HashSet<_> = set.iter().map(|(name, _)| name.clone()).collect();
    hidden.extend(parameters.into_iter().flatten().map(|p| p.name));
    set.retain(|(name, _)| declared.contains(name));
    let inner = functions_in(body).into_iter();
    let inner = inner.flat_map(|function| set_nonlocal(function, source));
    set.extend(inner.filter(|(name, _)| declared.contains(name) || !hidden.contains(name)));
    set
}

/// The outermost functions in `node`, which can be one itself.
fn functions_in(node: Node) -> Vec<Node> {
    match node.kind() {
        "function_definition" => vec![node],
        _ => named_operands(node)
            .into_iter()
            .flat_map(functions_in)
            .collect(),
    }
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
