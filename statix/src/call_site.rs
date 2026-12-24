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
        let mut before = passed(&stmts[..reached], Ends::BEFORE_CALL);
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
    bound_names(stmts)
        .into_iter()
        .filter(|n| *n == name)
        .count()
}

/// The name in each binding, but not in the repeated ones of loops.
pub fn bound_names(stmts: &[Stmt]) -> Vec<&str> {
    let mut bound = Vec::new();
    collect_bound(stmts, &mut bound);
    let names = bound.into_iter().filter_map(|stmt| match stmt {
        Stmt::Declaration { name, .. } | Stmt::Assignment { name, .. } | Stmt::Unread(name) => {
            Some(name.as_str())
        }
        _ => None,
    });
    names.collect()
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

/// The statements that end a path.
#[derive(Clone, Copy)]
pub(crate) struct Ends {
    /// `break` and `continue`: the path ends the run of the loop.
    leave: bool,
    /// `throw` and `raise`: no handler around them goes on.
    raise: bool,
    /// `return`, also with a handler around it that goes on: what runs before it can fail.
    any_return: bool,
}

impl Ends {
    const BEFORE_CALL: Self = Self {
        leave: true,
        raise: true,
        any_return: true,
    };
    pub(crate) const BEFORE_NEXT_RUN: Self = Self {
        leave: false,
        raise: true,
        any_return: false,
    };

    /// In a `try`, whose handler ends the path or goes on.
    pub(crate) fn inside_try(self, handler_ends: bool) -> Self {
        Self {
            raise: self.raise && handler_ends,
            ..self
        }
    }
}

/// Does no way through `stmts` lead behind them?
pub(crate) fn never_passed(stmts: &[Stmt]) -> bool {
    end(stmts, Ends::BEFORE_NEXT_RUN)
}

/// Is there a `finally` in `stmts` that can return?
pub(crate) fn finally_returns(stmts: &[Stmt]) -> bool {
    let is_finally =
        |stmt: &Stmt| matches!(stmt, Stmt::Site { kind, .. } if *kind == SiteKind::Finally);
    stmts.iter().any(|stmt| match stmt {
        Stmt::If { then_branch, .. } => {
            then_branch.first().is_some_and(is_finally) && has_return(then_branch)
        }
        _ => false,
    })
}

fn has_return(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Return(_) => true,
        Stmt::If {
            then_branch: a,
            else_branch,
            ..
        } => has_return(a) || has_return(else_branch.as_deref().unwrap_or_default()),
        Stmt::TryCatch {
            try_branch,
            catch_branch,
        } => has_return(try_branch) || has_return(catch_branch),
        _ => false,
    })
}

/// The statements of a loop `body` that can have run before its next run.
pub(crate) fn before_next_run(body: &[Stmt]) -> Vec<Stmt> {
    match never_passed(body) {
        true => vec![],
        false => passed(body, Ends::BEFORE_NEXT_RUN),
    }
}

/// `stmts` when control has passed them: a branch that always ends the path did not run.
fn passed(stmts: &[Stmt], ends: Ends) -> Vec<Stmt> {
    let only = |branch: &[Stmt]| Stmt::If {
        condition: Expr::Literal("true".to_string()),
        then_branch: passed(branch, ends),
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
                let leave = ends.leave && !is_loop(then_branch);
                let ends = Ends { leave, ..ends };
                match (end(then_branch, ends), end(other, ends)) {
                    (true, false) => only(other),
                    (false, true) => only(then_branch),
                    _ => Stmt::If {
                        condition: condition.clone(),
                        then_branch: passed(then_branch, ends),
                        else_branch: Some(passed(other, ends)),
                    },
                }
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => match end(catch_branch, ends) {
                true if !end(try_branch, ends) => only(try_branch),
                handlers_end => Stmt::TryCatch {
                    try_branch: passed(try_branch, ends.inside_try(handlers_end)),
                    catch_branch: passed(catch_branch, ends),
                },
            },
            other => other.clone(),
        })
        .collect()
}

/// The marker can stand behind the values of the run before.
fn is_loop(stmts: &[Stmt]) -> bool {
    let mut stmts = stmts.iter();
    stmts.any(|stmt| matches!(stmt, Stmt::Site { kind, .. } if *kind == SiteKind::Loop))
}

/// Do all ways through `stmts` end the path?
pub(crate) fn end(stmts: &[Stmt], ends: Ends) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Return(_) => ends.any_return || ends.raise,
        Stmt::Raise => ends.raise,
        Stmt::Leave => ends.leave,
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => end(then_branch, ends) && end(else_branch.as_deref().unwrap_or_default(), ends),
        Stmt::TryCatch {
            try_branch,
            catch_branch,
        } => end(try_branch, ends) && end(catch_branch, ends),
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
