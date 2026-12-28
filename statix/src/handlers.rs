//! What the handlers of a `try` see of the errors in it.

use models::ir::ast::{SiteKind, Stmt};

use crate::{
    blocks::without_returns,
    call_site::{Ends, either, end, only, passed},
    symbolic::has_effect,
};

/// The most statements in a `try`, with the ways to the handlers inside it.
// ponytail: each way repeats the statements before it, so they grow exponentially with nested
// `try`. Beyond this limit an error counts as going on. To lift it, let the evaluator keep the
// values at each error, instead of ways made of statements.
const MAX_SIZE: usize = 1_000;

/// Do the errors in a `try` count as going on, with a handler that goes on?
pub(crate) fn skips_errors(try_branch: &[Stmt], catch_branch: &[Stmt], ends: Ends) -> bool {
    // The values from before the `try` can be unknown and would hide the others.
    let is_hidden = ends.exact && !has_effect(catch_branch);
    let is_large = || size_of_ways(try_branch).1 > MAX_SIZE;
    !end(catch_branch, ends) && (is_hidden || is_large())
}

/// How many errors `stmts` have, and about how many statements with all ways to handlers in them.
fn size_of_ways(stmts: &[Stmt]) -> (usize, usize) {
    let add = |a: (usize, usize), b: (usize, usize)| (a.0 + b.0, a.1.saturating_add(b.1));
    let size_of = |stmt: &Stmt| match stmt {
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            let other = else_branch.as_deref().unwrap_or_default();
            add(size_of_ways(then_branch), size_of_ways(other))
        }
        Stmt::TryCatch {
            try_branch,
            catch_branch,
        } => {
            let (errors, size) = size_of_ways(try_branch);
            let ways = (errors, size.saturating_mul(errors + 1));
            add(ways, size_of_ways(catch_branch))
        }
        Stmt::Raise | Stmt::Return(_) | Stmt::Leave => (1, 1),
        _ => (0, 1),
    };
    stmts.iter().map(size_of).fold((0, 0), add)
}

/// A `try` when control has passed it.
pub(crate) fn passed_try(try_branch: &[Stmt], catch_branch: &[Stmt], ends: Ends) -> Stmt {
    match (end(try_branch, ends), end(catch_branch, ends)) {
        (false, true) => only(try_branch, ends),
        _ if skips_errors(try_branch, catch_branch, ends) => {
            let raise = false;
            Stmt::TryCatch {
                try_branch: passed(try_branch, Ends { raise, ..ends }),
                catch_branch: passed(catch_branch, ends),
            }
        }
        (true, false) => only(&caught(try_branch, catch_branch, ends), ends),
        _ => Stmt::TryCatch {
            try_branch: passed(try_branch, ends),
            catch_branch: passed(&caught(try_branch, catch_branch, ends), ends),
        },
    }
}

/// The statements of a `try` whose errors its handlers take: not those of its `else`.
pub(crate) fn before_else(try_branch: &[Stmt]) -> &[Stmt] {
    let is_else = |stmt: &Stmt| matches!(stmt, Stmt::Site { kind, .. } if *kind == SiteKind::Else);
    let end = try_branch.iter().position(is_else);
    &try_branch[..end.unwrap_or(try_branch.len())]
}

/// The handler `catch_branch`, behind the ways to it from the errors in `try_branch`. They stand
/// beside the way from before the `try`, as each call in it can fail.
pub(crate) fn caught(try_branch: &[Stmt], catch_branch: &[Stmt], ends: Ends) -> Vec<Stmt> {
    let mut ways = vec![vec![]];
    if !end(catch_branch, ends) {
        let inside = before_else(try_branch);
        ways.extend(ways_to_errors(inside, ends));
        // Its last values have no other way, and what runs before its end can fail.
        if end(try_branch, ends) {
            let ends_here = |stmt: &Stmt| end(std::slice::from_ref(stmt), ends);
            let at = inside.iter().position(ends_here).unwrap_or(inside.len());
            let last = without_returns(finally_after(inside, at));
            ways.push([&inside[..at], &last].concat());
        }
    }
    let mut stmts = either(ways);
    stmts.extend_from_slice(catch_branch);
    stmts
}

/// The statements on each way out of `stmts` by a `throw`, or by a `return` that does not end the
/// path: its value can fail.
fn ways_to_errors(stmts: &[Stmt], ends: Ends) -> Vec<Vec<Stmt>> {
    let mut found = Vec::new();
    if !ends.raise {
        return found;
    }
    for (i, stmt) in stmts.iter().enumerate() {
        let ways = match stmt {
            Stmt::Raise => vec![vec![]],
            Stmt::Return(_) if !ends.any_return => vec![vec![]],
            Stmt::If {
                then_branch,
                else_branch,
                ..
            } => {
                let other = else_branch.as_deref().unwrap_or_default();
                let branches = [then_branch, other];
                branches.map(|b| ways_to_errors(b, ends)).concat()
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                let mut ways = ways_to_errors(&caught(try_branch, catch_branch, ends), ends);
                // The error can be one that the handler does not take.
                ways.extend(ways_to_errors(try_branch, ends));
                ways
            }
            _ => continue,
        };
        // Without markers, which say what the block that they start is.
        let is_marker = |stmt: &Stmt| matches!(stmt, Stmt::Site { .. });
        let mut before = passed(&stmts[..i], ends);
        before.retain(|stmt| !is_marker(stmt));
        let last = passed(&without_returns(finally_after(stmts, i)), ends);
        for way in ways {
            let way = [&before[..], &way, &last].concat();
            if !found.contains(&way) {
                found.push(way);
            }
        }
    }
    found
}

/// Each `finally` in `stmts` whose `try` has the statement at `i`.
fn finally_after(stmts: &[Stmt], i: usize) -> Vec<Stmt> {
    let starts_in = |at: u32, stmt: &Stmt| matches!(stmt, Stmt::Site { span, .. } if (span.start_byte..span.end_byte).contains(&at));
    let is_after = |(j, stmt): &(usize, &Stmt)| {
        // The marker of the `try` is the last one around its `finally`.
        finally_start(stmt).is_some_and(|at| {
            let start = stmts[..*j].iter().rposition(|stmt| starts_in(at, stmt));
            start.is_some_and(|start| start < i)
        })
    };
    let later = stmts.iter().enumerate().skip(i + 1).filter(is_after);
    later.map(|(_, stmt)| stmt.clone()).collect()
}

fn finally_start(stmt: &Stmt) -> Option<u32> {
    let Stmt::If { then_branch, .. } = stmt else {
        return None;
    };
    match then_branch.first()? {
        Stmt::Site { span, kind } if *kind == SiteKind::Finally => Some(span.start_byte),
        _ => None,
    }
}
