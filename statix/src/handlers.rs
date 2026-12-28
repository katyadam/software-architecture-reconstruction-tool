//! What the handlers of a `try` see of the errors in it.

use models::ir::ast::{SiteKind, Stmt};

use crate::{
    call_site::{Ends, either, end, has_return, only, passed},
    symbolic::has_effect,
};

/// A `try` when control has passed it.
pub(crate) fn passed_try(try_branch: &[Stmt], catch_branch: &[Stmt], ends: Ends) -> Stmt {
    match (end(try_branch, ends), end(catch_branch, ends)) {
        (false, true) => only(try_branch, ends),
        // The values from before the `try` can be unknown and would hide the others.
        (_, false) if ends.exact && !has_effect(catch_branch) => {
            let raise = false;
            Stmt::TryCatch {
                try_branch: passed(try_branch, Ends { raise, ..ends }),
                catch_branch: catch_branch.to_vec(),
            }
        }
        (true, false) if !has_return(try_branch) => {
            only(&caught(try_branch, catch_branch, ends), ends)
        }
        _ => Stmt::TryCatch {
            try_branch: passed(try_branch, ends),
            catch_branch: passed(&caught(try_branch, catch_branch, ends), ends),
        },
    }
}

/// The handler `catch_branch`, behind the ways to it from the errors in `try_branch`. They stand
/// beside the way from before the `try`, as each call in it can fail.
pub(crate) fn caught(try_branch: &[Stmt], catch_branch: &[Stmt], ends: Ends) -> Vec<Stmt> {
    let mut ways = vec![vec![]];
    if !end(catch_branch, ends) {
        ways.extend(ways_to_errors(try_branch, ends));
    }
    let mut stmts = either(ways);
    stmts.extend_from_slice(catch_branch);
    stmts
}

/// The statements on each way to a `throw` in the `try` with the statements `stmts`, and to a
/// `return` that does not end the path: its value can fail.
fn ways_to_errors(stmts: &[Stmt], ends: Ends) -> Vec<Vec<Stmt>> {
    let is_else = |stmt: &Stmt| matches!(stmt, Stmt::Site { kind, .. } if *kind == SiteKind::Else);
    let mut found = Vec::new();
    for (i, stmt) in stmts.iter().take_while(|stmt| !is_else(stmt)).enumerate() {
        let ways = match stmt {
            Stmt::Raise if ends.raise => vec![vec![]],
            Stmt::Return(_) if ends.raise && !ends.any_return => vec![vec![]],
            Stmt::If {
                then_branch,
                else_branch,
                ..
            } => {
                let other = else_branch.as_deref().unwrap_or_default();
                [then_branch, other]
                    .map(|b| ways_to_errors(b, ends))
                    .concat()
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                let mut ways = ways_to_errors(&caught(try_branch, catch_branch, ends), ends);
                // The error can be one that the handler does not take.
                if end(catch_branch, ends) {
                    ways.extend(ways_to_errors(try_branch, ends));
                }
                ways
            }
            _ => continue,
        };
        // Without markers, which say what the block that they start is.
        let is_marker = |stmt: &Stmt| matches!(stmt, Stmt::Site { .. });
        let mut before = passed(&stmts[..i], ends);
        before.retain(|stmt| !is_marker(stmt));
        for way in ways {
            let way = [before.clone(), way].concat();
            if !found.contains(&way) {
                found.push(way);
            }
        }
    }
    found
}
