//! Takes the values of variables out of the functions once the REST calls and messages have them.
//! Later steps read a target as text, where the path `/items` looks like a variable `items`.

use models::ir::{
    ast::{Expr, Stmt},
    language::Language,
    project::TypedFileRecord,
};

pub(super) fn forget(files: &mut [TypedFileRecord]) {
    let go = files.iter_mut().filter(|f| f.language == Language::Go);
    let functions = go.flat_map(|file| &mut file.callables);
    for statement in functions.flat_map(|function| &mut function.ast.statements) {
        match statement {
            // The variable still hides others of its name.
            Stmt::Declaration { value, .. } => *value = Expr::Empty,
            Stmt::Assignment { name, .. } => {
                *statement = Stmt::Declaration {
                    name: std::mem::take(name),
                    dtype: None,
                    value: Expr::Empty,
                }
            }
            _ => {}
        }
    }
}
