//! The statements that can have run when control reaches one call of a function.

use models::ir::ast::{Expr, SiteKind, Stmt};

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
    /// In a `finally`: branches of its `try` that returned lead there too.
    after_return: bool,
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
        // The marker of the `try` comes before its statements.
        let is_around = |stmt| self.inside(stmt).is_some();
        let (reached, after_return) = match inner.after_return {
            true => match stmts[..i].iter().rposition(is_around) {
                Some(start) => (start, false),
                None => (0, true),
            },
            false => (i, false),
        };
        let mut before = passed(&stmts[..reached], true);
        before.extend_from_slice(&stmts[reached..i]);
        before.extend(inner.before);
        let mut later = inner.later;
        if let Some(later) = &mut later {
            later.since.extend(self.each_optional(&stmts[i + 1..]));
        }
        let path = Path {
            before,
            later,
            after_return,
        };
        let kind = match stmts {
            [Stmt::Site { kind, .. }, ..] => *kind,
            _ => SiteKind::Statement,
        };
        Some(match kind {
            SiteKind::Statement | SiteKind::Loop | SiteKind::Else => path,
            SiteKind::Finally => Path {
                after_return: true,
                ..path
            },
            SiteKind::Later => Path {
                later: Some(Later {
                    since: vec![],
                    own: path.into_statements(),
                }),
                ..Path::default()
            },
        })
    }

    /// The path inside `stmt`, if it has the byte.
    fn inside(&self, stmt: &Stmt) -> Option<Path> {
        match stmt {
            Stmt::Site { span, kind } => {
                (span.start_byte..span.end_byte)
                    .contains(&self.at)
                    .then(|| Path {
                        before: vec![],
                        later: self.runs_later.then(Later::default),
                        after_return: *kind == SiteKind::Finally,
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
            } => {
                if let Some(mut path) = self.path(try_branch) {
                    if let Some(later) = &mut path.later {
                        later.since.extend(self.each_optional(catch_branch));
                    }
                    return Some(path);
                }
                let mut path = self.path(catch_branch)?;
                // The error can come from any place in the `try`, but not from its `else`.
                let is_else = |stmt: &Stmt| matches!(stmt, Stmt::Site { kind, .. } if *kind == SiteKind::Else);
                let end = try_branch.iter().position(is_else);
                let mut before = self.each_optional(&try_branch[..end.unwrap_or(try_branch.len())]);
                before.append(&mut path.before);
                Some(Path { before, ..path })
            }
            _ => None,
        }
    }

    /// The assignments in `stmts`, each of which may have run or not.
    fn each_optional(&self, stmts: &[Stmt]) -> Vec<Stmt> {
        let mut bound = Vec::new();
        collect_bound(stmts, &mut bound);
        let stmts = bound.into_iter().map(|stmt| match stmt {
            Stmt::Declaration { .. } if self.block_scope => stmt.clone(),
            _ => optional(vec![stmt.clone()]),
        });
        let stmts: Vec<Stmt> = stmts.collect();
        // One block, so that the variables it declares end with it.
        match self.block_scope && !stmts.is_empty() {
            true => vec![optional(stmts)],
            false => stmts,
        }
    }
}

/// How often `stmts` bind `name`, also in code that is not read.
pub fn count_bindings(stmts: &[Stmt], name: &str) -> usize {
    let mut bound = Vec::new();
    collect_bound(stmts, &mut bound);
    let names = bound.into_iter().filter(|stmt| match stmt {
        Stmt::Declaration { name: n, .. } | Stmt::Assignment { name: n, .. } | Stmt::Unread(n) => {
            n == name
        }
        _ => false,
    });
    names.count()
}

fn optional(stmts: Vec<Stmt>) -> Stmt {
    Stmt::If {
        condition: Expr::Empty,
        then_branch: stmts,
        else_branch: None,
    }
}

pub(crate) fn collect_bound<'a>(stmts: &'a [Stmt], bound: &mut Vec<&'a Stmt>) {
    for stmt in stmts {
        match stmt {
            Stmt::Declaration { .. }
            | Stmt::Assignment { .. }
            | Stmt::Replay { .. }
            | Stmt::Unread(_) => bound.push(stmt),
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
/// `same_run`: one that ends the run of the loop neither.
fn passed(stmts: &[Stmt], same_run: bool) -> Vec<Stmt> {
    let only = |branch: &[Stmt]| Stmt::If {
        condition: Expr::Literal("true".to_string()),
        then_branch: passed(branch, same_run),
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
                let is_loop = matches!(
                    then_branch[..],
                    [
                        Stmt::Site {
                            kind: SiteKind::Loop,
                            ..
                        },
                        ..
                    ]
                );
                let same_run = same_run && !is_loop;
                match (returns(then_branch, same_run), returns(other, same_run)) {
                    (true, false) => only(other),
                    (false, true) => only(then_branch),
                    _ => Stmt::If {
                        condition: condition.clone(),
                        then_branch: passed(then_branch, same_run),
                        else_branch: Some(passed(other, same_run)),
                    },
                }
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => match returns(catch_branch, same_run) && !returns(try_branch, same_run) {
                true => only(try_branch),
                false => Stmt::TryCatch {
                    try_branch: passed(try_branch, same_run),
                    catch_branch: passed(catch_branch, same_run),
                },
            },
            other => other.clone(),
        })
        .collect()
}

/// Do all ways through `stmts` return? `or_leave`: or end the run of the loop.
fn returns(stmts: &[Stmt], or_leave: bool) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Return(_) => true,
        Stmt::Leave => or_leave,
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            returns(then_branch, or_leave)
                && returns(else_branch.as_deref().unwrap_or_default(), or_leave)
        }
        Stmt::TryCatch {
            try_branch,
            catch_branch,
        } => returns(try_branch, or_leave) && returns(catch_branch, or_leave),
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
            kind: SiteKind::Statement,
        };
        let stmts = [site(10, 20), Stmt::Return(Expr::Empty), site(30, 40)];
        let steps = |at| path_to(&stmts, at, false, true).map(|path| path.len());
        assert_eq!([steps(5), steps(25), steps(40)], [None; 3]);
        assert_eq!([steps(10), steps(30)], [Some(0), Some(2)]);
    }
}
