//! The statements that can have run when control reaches one call of a function.

use std::collections::BTreeSet;

use models::ir::ast::{Expr, Stmt};

/// A place in a function.
#[derive(Clone, Copy, Debug)]
pub struct CallSite {
    /// Bytes from the start of the function.
    pub offset: u32,
    /// The code there runs at an unknown later time, like the body of a nested function.
    pub runs_later: bool,
}

/// The statements on the way to byte `at`, those of the branches around it spliced in.
/// `None` if no statement has that byte. `block_scope`: a variable ends with its block.
pub(crate) fn path_to(
    stmts: &[Stmt],
    at: u32,
    runs_later: bool,
    block_scope: bool,
) -> Option<Vec<Stmt>> {
    let search = Search {
        at,
        runs_later,
        block_scope,
    };
    search.path(stmts).map(Path::into_statements)
}

/// One of `paths` runs. Halved, so that a long `switch` does not nest deeply.
pub(crate) fn either(mut paths: Vec<Vec<Stmt>>) -> Vec<Stmt> {
    if paths.iter().all(Vec::is_empty) {
        return vec![];
    }
    if paths.len() == 1 {
        return paths.remove(0);
    }
    let others = paths.split_off(paths.len().div_ceil(2));
    vec![Stmt::If {
        condition: Expr::Empty,
        then_branch: either(paths),
        else_branch: Some(either(others)),
    }]
}

struct Search {
    at: u32,
    runs_later: bool,
    block_scope: bool,
}

#[derive(Default)]
struct Path {
    before: Vec<Stmt>,
    /// Set inside code that runs later.
    later: Option<Later>,
}

#[derive(Default)]
struct Later {
    /// What the code around it can assign until then.
    since: Vec<Stmt>,
    /// The statements of that code itself.
    own: Vec<Stmt>,
}

impl Path {
    fn into_statements(self) -> Vec<Stmt> {
        let mut stmts = self.before;
        if let Some(later) = self.later {
            stmts.extend(later.since);
            stmts.extend(later.own);
        }
        stmts
    }
}

impl Search {
    fn path(&self, stmts: &[Stmt]) -> Option<Path> {
        // Backwards: the marker of a statement comes before the markers inside it.
        let (i, inner) = stmts
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, stmt)| Some((i, self.inside(stmt)?)))?;
        let mut before = passed(&stmts[..i]);
        before.extend(inner.before);
        let mut later = inner.later;
        if let Some(later) = &mut later {
            later.since.extend(self.each_optional(&stmts[i + 1..]));
        }
        let path = Path { before, later };
        if !matches!(
            stmts,
            [
                Stmt::Site {
                    runs_later: true,
                    ..
                },
                ..
            ]
        ) {
            return Some(path);
        }
        let own = path.into_statements();
        Some(Path {
            before: vec![],
            later: Some(Later { since: vec![], own }),
        })
    }

    /// The path inside `stmt`, if it has the byte.
    fn inside(&self, stmt: &Stmt) -> Option<Path> {
        match stmt {
            Stmt::Site { span, .. } => {
                (span.start_byte..span.end_byte)
                    .contains(&self.at)
                    .then(|| Path {
                        before: vec![],
                        later: self.runs_later.then(Later::default),
                    })
            }
            Stmt::If {
                then_branch,
                else_branch,
                ..
            } => self
                .path(then_branch)
                .or_else(|| self.path(else_branch.as_deref()?)),
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => self.path(try_branch).or_else(|| {
                let mut path = self.path(catch_branch)?;
                // The error can come from any place in the `try`.
                let mut before = self.each_optional(try_branch);
                before.append(&mut path.before);
                Some(Path { before, ..path })
            }),
            _ => None,
        }
    }

    /// The assignments in `stmts`, each of which may have run or not.
    fn each_optional(&self, stmts: &[Stmt]) -> Vec<Stmt> {
        let mut bound = Vec::new();
        collect_bound(stmts, &mut bound);
        let hidden: BTreeSet<&String> = match self.block_scope {
            true => bound.iter().filter_map(|stmt| declared(stmt)).collect(),
            false => BTreeSet::new(),
        };
        bound
            .iter()
            .filter(|stmt| !matches!(stmt, Stmt::Declaration { name, .. } | Stmt::Assignment { name, .. } if hidden.contains(name)))
            .map(|stmt| Stmt::If {
                condition: Expr::Empty,
                then_branch: vec![(*stmt).clone()],
                else_branch: None,
            })
            .collect()
    }
}

fn collect_bound<'a>(stmts: &'a [Stmt], bound: &mut Vec<&'a Stmt>) {
    for stmt in stmts {
        match stmt {
            Stmt::Declaration { .. } | Stmt::Assignment { .. } => bound.push(stmt),
            Stmt::If {
                then_branch,
                else_branch,
                ..
            } => {
                collect_bound(then_branch, bound);
                collect_bound(else_branch.as_deref().unwrap_or_default(), bound);
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                collect_bound(try_branch, bound);
                collect_bound(catch_branch, bound);
            }
            _ => {}
        }
    }
}

/// The name that `stmt` declares.
pub(crate) fn declared(stmt: &Stmt) -> Option<&String> {
    match stmt {
        Stmt::Declaration { name, .. } => Some(name),
        _ => None,
    }
}

/// `stmts` when control has passed them: a branch that always returns did not run.
fn passed(stmts: &[Stmt]) -> Vec<Stmt> {
    let only = |branch: &[Stmt]| Stmt::If {
        condition: Expr::Literal("true".to_string()),
        then_branch: passed(branch),
        else_branch: None,
    };
    stmts
        .iter()
        .map(|stmt| match stmt {
            Stmt::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let other = else_branch.as_deref().unwrap_or_default();
                match (returns(then_branch), returns(other)) {
                    (true, false) => only(other),
                    (false, true) => only(then_branch),
                    _ => Stmt::If {
                        condition: condition.clone(),
                        then_branch: passed(then_branch),
                        else_branch: Some(passed(other)),
                    },
                }
            }
            other => other.clone(),
        })
        .collect()
}

/// Do all ways through `stmts` return?
fn returns(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Return(_) => true,
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => returns(then_branch) && returns(else_branch.as_deref().unwrap_or_default()),
        Stmt::TryCatch {
            try_branch,
            catch_branch,
        } => returns(try_branch) && returns(catch_branch),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use models::source_code::SourceSpan;

    #[test]
    fn a_byte_without_a_statement_has_no_path() {
        let site = |start, end| Stmt::Site {
            span: SourceSpan::new(start, end),
            runs_later: false,
        };
        let stmts = [site(10, 20), Stmt::Return(Expr::Empty), site(30, 40)];
        let steps = |at| path_to(&stmts, at, false, true).map(|path| path.len());
        assert_eq!([steps(5), steps(25), steps(40)], [None; 3]);
        assert_eq!([steps(10), steps(30)], [Some(0), Some(2)]);
    }
}
