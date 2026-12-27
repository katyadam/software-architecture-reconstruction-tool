//! `name := value` inside expressions: it binds in the function, before the code after it.

use std::collections::HashSet;

use models::{
    ir::ast::{Expr, SiteKind, Stmt},
    source_code::SourceSpan,
};
use tree_sitter::Node;

use super::{
    bindings::{bind, lenient},
    parse_expr,
};
use crate::{blocks::may_run, env_lookup::has_name_hole, util::named_operands};

/// What a condition was.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Side {
    True,
    False,
}

/// When a walrus has run once control is behind the expression.
#[derive(Clone, Copy, PartialEq)]
enum When {
    Always,
    /// Certainly if the whole condition had this value: `n and (a := x)`, `n or (a := x)`.
    If(Side),
    Maybe,
    /// In a comprehension, whose variables its value can read.
    InScope,
}

impl When {
    /// For a part that runs `part` if the whole does.
    fn part(self, part: Self) -> Self {
        match self {
            Self::InScope => self,
            _ => part,
        }
    }
}

/// The names that the expressions of `node` bind, not those of the blocks in it: a statement or a
/// condition. For a condition [`bound_if`] gives the others.
pub(crate) fn bound_before(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Vec<Stmt> {
    let read = node.child_by_field_name("condition").unwrap_or(node);
    let mut found = walruses(read, source);
    found.retain(|(_, when)| !matches!(when, When::If(_)));
    let bound = found.into_iter().flat_map(|(walrus, when)| {
        let bound = vec![binding(walrus, when == When::InScope, source, scope_vars)];
        let mut stmts = match when {
            When::Always => bound,
            _ => may_run(bound),
        };
        stmts.push(rest(walrus, node));
        stmts
    });
    bound.collect()
}

/// The names that only a part of `condition` binds, for the branch where it was `side`.
pub(crate) fn bound_if(
    condition: Node,
    side: Side,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Vec<Stmt> {
    let mut found = walruses(condition, source);
    found.retain(|(_, when)| matches!(when, When::If(_)));
    let bound = found.into_iter().flat_map(|(walrus, when)| {
        let bound = vec![binding(walrus, false, source, scope_vars)];
        match when == When::If(side) {
            true => [bound, vec![rest(walrus, condition)]].concat(),
            false => may_run(bound),
        }
    });
    bound.collect()
}

/// The names that the lambda or comprehension `scope` binds, for the code in it.
pub(super) fn bound_in_scope(scope: Node, source: &str) -> Vec<Stmt> {
    if !source[scope.byte_range()].contains(":=") {
        return vec![];
    }
    let mut found = Vec::new();
    walk_parts(scope, When::InScope, &mut found);
    let mut scope_vars = HashSet::new();
    let bound = found.into_iter();
    bound
        .map(|(walrus, _)| binding(walrus, true, source, &mut scope_vars))
        .collect()
}

/// `in_scope`: only a literal has a value.
fn binding(walrus: Node, in_scope: bool, source: &str, scope_vars: &mut HashSet<String>) -> Stmt {
    let part = |name| walrus.child_by_field_name(name);
    let name = part("name").map_or("", |name| &source[name.byte_range()]);
    let value = part("value").and_then(|value| parse_expr(value, source).ok());
    let value = value
        .filter(|value| !in_scope || matches!(value, Expr::Literal(text) if !has_name_hole(text)));
    let value = lenient(value.unwrap_or_default(), scope_vars);
    bind(name.to_string(), value, scope_vars)
}

/// The code of `around` that runs after `walrus`.
fn rest(walrus: Node, around: Node) -> Stmt {
    Stmt::Site {
        span: SourceSpan::new(walrus.end_byte() as u32, around.end_byte() as u32),
        kind: SiteKind::Statement,
    }
}

/// Each walrus in the condition or statement `node`, in the order in which they run.
fn walruses<'t>(node: Node<'t>, source: &str) -> Vec<(Node<'t>, When)> {
    let mut found = Vec::new();
    // Few statements have one.
    if source[node.byte_range()].contains(":=") {
        walk(node, When::Always, [true; 2], &mut found);
    }
    found
}

/// Adds each walrus in the expression `node` that runs `when`, in the order in which they run.
/// `tells`: was `node` true if the whole condition was, and false if that was?
fn walk<'t>(node: Node<'t>, when: When, tells: [bool; 2], found: &mut Vec<(Node<'t>, When)>) {
    match node.kind() {
        "boolean_operator" => {
            let is_and = node
                .child_by_field_name("operator")
                .is_some_and(|o| o.kind() == "and");
            let [if_true, if_false] = tells;
            let (tells, side) = match is_and {
                true => ([if_true, false], if_true.then_some(Side::True)),
                false => ([false, if_false], if_false.then_some(Side::False)),
            };
            let right = when.part(side.map_or(When::Maybe, When::If));
            for (field, when) in [("left", when), ("right", right)] {
                if let Some(part) = node.child_by_field_name(field) {
                    walk(part, when, tells, found);
                }
            }
        }
        "parenthesized_expression" => {
            for part in named_operands(node) {
                walk(part, when, tells, found);
            }
        }
        "conditional_expression" => {
            if let [value, condition, other] = named_operands(node)[..] {
                let side = when.part(When::Maybe);
                walk(condition, when, [false; 2], found);
                walk(value, side, [false; 2], found);
                walk(other, side, [false; 2], found);
            }
        }
        "named_expression" => {
            walk_parts(node, when, found);
            found.push((node, when));
        }
        "list_comprehension"
        | "set_comprehension"
        | "dictionary_comprehension"
        | "generator_expression" => walk_parts(node, When::InScope, found),
        "lambda" | "function_definition" | "class_definition" | "block" => {}
        _ => walk_parts(node, when, found),
    }
}

fn walk_parts<'t>(node: Node<'t>, when: When, found: &mut Vec<(Node<'t>, When)>) {
    for part in named_operands(node) {
        walk(part, when, [false; 2], found);
    }
}
