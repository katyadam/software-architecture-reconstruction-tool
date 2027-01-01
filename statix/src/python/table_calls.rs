//! Calls of a function that a dictionary holds: `handler = HANDLERS.get(key)`, then
//! `handler(message)`. Which entry runs is not known, so each counts.

use std::collections::HashSet;

use models::ir::ast::{Expr, Stmt};
use tree_sitter::Node;

use super::{
    loop_elements::descendants,
    loop_values::assigned,
    parser::{bind, parse_expr},
};
use crate::{or_value::ENTRY_CALL, util::named_operands};

/// What `function(args)` runs, if `function` is an entry of a dictionary that code does not change,
/// or a variable with one.
pub(super) fn entry_calls(function: Node, args: &[Expr], source: &str) -> Option<Expr> {
    let read = match function.kind() {
        "identifier" => assigned(function, source)?,
        _ => function,
    };
    let table = match read.kind() {
        "subscript" => read.child_by_field_name("value")?,
        _ => {
            let method = read.child_by_field_name("function")?;
            let name = method.child_by_field_name("attribute")?;
            let object = method.child_by_field_name("object")?;
            (&source[name.byte_range()] == "get").then_some(object)?
        }
    };
    let entries = assigned(table, source).filter(|value| value.kind() == "dictionary")?;
    let module = std::iter::successors(Some(table), Node::parent).last()?;
    // `OTHER = HANDLERS = {..}` and `OTHER = HANDLERS`
    let is_table = |node: Node| source[node.byte_range()] == source[table.byte_range()];
    let rights = descendants(module)
        .into_iter()
        .filter(|n| n.kind() == "assignment");
    let mut rights = rights.filter_map(|assignment| assignment.child_by_field_name("right"));
    let has_other_name = entries.parent()?.parent()?.kind() == "assignment" || rights.any(is_table);
    let calls = named_operands(entries).into_iter().filter_map(|entry| {
        let function = entry.child_by_field_name("value")?;
        let (name, receiver) = match parse_expr(function, source).ok()? {
            Expr::Var(name) => (name, None),
            Expr::Attr { object, field } => (field, Some(object)),
            _ => return None,
        };
        let args = args.to_vec();
        Some(Expr::Call {
            name,
            receiver,
            args,
        })
    });
    // One in the arguments of another would be there once for each entry.
    let is_nested = format!("{args:?}").contains(ENTRY_CALL);
    (!has_other_name && !is_nested).then(|| Expr::Call {
        name: ENTRY_CALL.to_string(),
        receiver: None,
        args: calls.collect(),
    })
}

/// Binds the arguments in the statement `node` that are such calls, by their text, as a destination
/// is read by that.
pub(super) fn entry_arguments(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Vec<Stmt> {
    let mut bound = Vec::new();
    let mut pending = named_operands(node);
    while let Some(part) = pending.pop() {
        let is_argument = part.parent().is_some_and(|p| p.kind() == "argument_list");
        let call = Some(part).filter(|part| part.kind() != "await");
        let call = call.or_else(|| part.named_child(0)).filter(|_| is_argument);
        let function = call.and_then(|call| call.child_by_field_name("function"));
        if function.is_some_and(|function| entry_calls(function, &[], source).is_some())
            && let Ok(call) = parse_expr(part, source)
        {
            bound.push(bind(
                source[part.byte_range()].to_string(),
                call,
                scope_vars,
            ));
        }
        if part.kind() != "block" {
            pending.extend(named_operands(part));
        }
    }
    bound
}
