//! Calls of a function that a dictionary holds: `handler = HANDLERS.get(key)`, then
//! `handler(message)`. Which entry runs is not known, so each counts.

use std::collections::HashSet;

use models::ir::ast::{Expr, SiteKind, Stmt};
use tree_sitter::Node;

use super::{
    loop_elements::{descendants, entry},
    loop_values::{assigned, only_value},
    parser::{bind, parse_expr},
};
use crate::{
    or_value::ENTRY_CALL,
    strings::unquote,
    util::{named_operands, site},
};

/// Most entries of a table that is read: each call runs all, and a function can run only so many.
const MAX_ENTRIES: usize = 64;

/// What `function(args)` runs, if `function` is an entry of a dictionary that code does not change,
/// or a variable with one.
pub(super) fn entry_calls(function: Node, args: &[Expr], source: &str) -> Option<Expr> {
    let read = match function.kind() {
        // Most calls are of functions: the text tells that faster than the tree.
        "identifier" if !is_set(&source[function.byte_range()], source) => return None,
        "identifier" => assigned(function, source)?,
        "subscript" | "call" => function,
        _ => return None,
    };
    let (table, key) = table_read_by(read, source)?;
    let key = &source[key.byte_range()];
    let entries = only_value(table, true, source).filter(|value| value.kind() == "dictionary")?;
    let functions = match unquote(key) {
        Some(_) => vec![entry(entries, key, source)?],
        None => {
            let entries = named_operands(entries).into_iter();
            Vec::from_iter(entries.filter_map(|entry| entry.child_by_field_name("value")))
        }
    };
    // One in the arguments of another would be there once for each entry.
    let is_nested = format!("{args:?}").contains(ENTRY_CALL);
    if is_nested || functions.len() > MAX_ENTRIES || has_other_name(table, entries, source) {
        return None;
    }
    // Any other value could be a call of the same table.
    let names = functions.into_iter();
    let names = names.filter(|f| matches!(f.kind(), "identifier" | "attribute"));
    let calls = names.filter_map(|function| {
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
    Some(Expr::Call {
        name: ENTRY_CALL.to_string(),
        receiver: None,
        args: calls.collect(),
    })
}

/// Is there `name = ..` or `name: T = ..` in `source`?
fn is_set(name: &str, source: &str) -> bool {
    let mut places = source.match_indices(name);
    places.any(|(at, _)| {
        source[at + name.len()..]
            .trim_start()
            .starts_with(['=', ':'])
    })
}

/// `T` and `key` of `T[key]` and `T.get(key)`.
fn table_read_by<'t>(read: Node<'t>, source: &str) -> Option<(Node<'t>, Node<'t>)> {
    if read.kind() == "subscript" {
        let table = read.child_by_field_name("value")?;
        return Some((table, read.child_by_field_name("subscript")?));
    }
    let method = read.child_by_field_name("function")?;
    let name = method.child_by_field_name("attribute")?;
    let table = method.child_by_field_name("object")?;
    let key = *named_operands(read.child_by_field_name("arguments")?).first()?;
    (&source[name.byte_range()] == "get").then_some((table, key))
}

/// Is there `OTHER = T` or `OTHER = T = {..}`, with `entries` as the value of `T`?
fn has_other_name(table: Node, entries: Node, source: &str) -> bool {
    let module = std::iter::successors(Some(table), Node::parent).last();
    let mut nodes = module.map_or(vec![], descendants).into_iter();
    let is_table = |right: Node| source[right.byte_range()] == source[table.byte_range()];
    let around = entries.parent().and_then(|assignment| assignment.parent());
    around.is_some_and(|around| around.kind() == "assignment")
        || nodes.any(|node| {
            node.kind() == "assignment" && node.child_by_field_name("right").is_some_and(is_table)
        })
}

/// Binds the arguments in the statement `node` that are such calls, by their text, as a destination
/// is read by that. Only for what the statement calls.
pub(super) fn entry_arguments(
    node: Node,
    source: &str,
    scope_vars: &HashSet<String>,
) -> Option<Stmt> {
    // A call in a call; most statements have none.
    let calls = source[node.byte_range()].matches('(').count();
    if !matches!(node.kind(), "expression_statement" | "return_statement") || calls < 2 {
        return None;
    }
    let mut bound = vec![site(node, SiteKind::ForCalls)];
    for part in descendants(node) {
        let call = match part.kind() {
            "call" => part,
            "await" => part.named_child(0).unwrap_or(part),
            _ => continue,
        };
        let around = part.parent().map_or("", |around| around.kind());
        let is_argument = matches!(around, "argument_list" | "keyword_argument");
        let function = call.child_by_field_name("function").filter(|_| is_argument);
        if function.is_some_and(|function| entry_calls(function, &[], source).is_some())
            && let Ok(call) = parse_expr(part, source)
        {
            let text = source[part.byte_range()].to_string();
            bound.push(bind(text, call, &mut scope_vars.clone()));
        }
    }
    (bound.len() > 1).then(|| Stmt::If {
        condition: Expr::Literal("false".to_string()),
        then_branch: bound,
        else_branch: None,
    })
}
