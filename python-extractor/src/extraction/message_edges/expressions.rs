//! Destinations that are expressions: what they are made of, and what the evaluator reads of them.

use models::{
    AssignmentKey, ParsedCallable, Scope,
    ir::{
        ast::{Expr, SiteKind, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{
    bindings::count_bindings,
    python::{env_lookup::env_lookup_in, parser::parse_text},
    strings::unquote,
    util::named_operands,
};
use tree_sitter::{Node, Parser, Tree};

use crate::extraction::restcalls::evaluation::{
    helper_calls::bind_expr, text_calls::as_text_calls,
};

/// Is `source`, a destination in `function` (name and hash) of `file`, made of other values? Then
/// a name in it is not the destination. That of a loop is no name of the module either.
pub fn is_composed(source: &str, function: (&str, &str), file: &TypedFileRecord) -> bool {
    match source.chars().all(|c| c.is_alphanumeric() || c == '_') {
        true => is_loop_variable(source, function, file),
        false => has_operands(source),
    }
}

/// Is `name` the target of a loop or comprehension in the function, and nothing else there?
fn is_loop_variable(name: &str, (function, hash): (&str, &str), file: &TypedFileRecord) -> bool {
    let assigned = AssignmentKey {
        scope: Scope::Function(function.to_string()),
        variable_name: name.to_string(),
    };
    let mut callables = file.callables.iter();
    let function = callables.find(|c| c.metadata.hash == hash);
    function.is_some_and(|ParsedCallable { metadata, ast }| {
        is_loop_target(name, &ast.statements)
            && !metadata.parameters.iter().any(|p| p.name == name)
            && !file.assignments.contains_key(&assigned)
    })
}

/// The targets of a loop are bound first in its body, those of a comprehension in a branch that
/// never runs.
fn is_loop_target(name: &str, stmts: &[Stmt]) -> bool {
    let mut is_start = false;
    stmts.iter().any(|stmt| match stmt {
        Stmt::Site { kind, .. } => {
            is_start = *kind == SiteKind::Loop;
            false
        }
        Stmt::Declaration { name: bound, .. } | Stmt::Assignment { name: bound, .. } => {
            is_start && bound == name
        }
        Stmt::If {
            condition: Expr::Literal(text),
            then_branch,
            ..
        } if text == "false" => count_bindings(then_branch, name) > 0,
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            is_loop_target(name, then_branch)
                || is_loop_target(name, else_branch.as_deref().unwrap_or_default())
        }
        Stmt::TryCatch {
            try_branch,
            catch_branch,
        } => is_loop_target(name, try_branch) || is_loop_target(name, catch_branch),
        _ => false,
    })
}

/// Is `source` more than a literal, a name, a lookup or the call of a function?
pub(super) fn has_operands(source: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    if source.chars().all(is_part) || unquote(source).is_some() {
        return false;
    }
    if env_lookup_in(source).is_some_and(|lookup| lookup.open_default.is_none()) {
        return false;
    }
    let Some((code, tree)) = parse(source) else {
        return false;
    };
    let mut node = tree
        .root_node()
        .named_child(0)
        .and_then(|n| n.named_child(0));
    while let Some(inner) = node.filter(|n| n.kind() == "parenthesized_expression") {
        node = named_operands(inner).first().copied();
    }
    node.is_some_and(|node| match node.kind() {
        "boolean_operator"
        | "binary_operator"
        | "conditional_expression"
        | "concatenated_string" => true,
        "string" => named_operands(node)
            .iter()
            .any(|part| part.kind() == "interpolation"),
        "call" => is_text_method(node, &code),
        _ => false,
    })
}

/// `"{}.v1".format(x)`.
fn is_text_method(call: Node, code: &str) -> bool {
    let method = call
        .child_by_field_name("function")
        .and_then(|function| function.child_by_field_name("attribute"));
    method.is_some_and(|m| matches!(&code[m.byte_range()], "format" | "join" | "replace"))
}

/// The tree of an expression, in parentheses: they allow line breaks, as in the call it comes
/// from.
pub(super) fn parse(expression: &str) -> Option<(String, Tree)> {
    let code = format!("({expression})");
    let mut parser = Parser::new();
    parser.set_language(&statix::python::ts_language()).ok()?;
    let tree = parser.parse(&code, None)?;
    let root = tree.root_node();
    (!root.has_error() && root.named_child_count() == 1).then_some((code, tree))
}

/// `source`, a destination in the function `hash` of `file`, for the evaluator, and the helpers
/// it runs.
pub fn bind_destination(
    source: &str,
    hash: &str,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> Option<(Expr, Vec<(String, ParsedCallable)>)> {
    let (value, helpers) = bind_expr(&parse_text(source)?, hash, file, files);
    Some((as_text_calls(value), helpers))
}
