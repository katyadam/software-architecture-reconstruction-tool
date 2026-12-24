//! Evaluates the code of any file, for values that come from more than one.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use models::{
    ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{
    callables::IndexedCallables,
    objects::{Env, Evaluate, Object},
};

use crate::pipeline::pass3::callables::FileEvaluation;

pub(super) struct Evaluations<'a> {
    files: &'a [TypedFileRecord],
    callables: &'a IndexedCallables<'a>,
    env_of: &'a dyn Fn(&TypedFileRecord) -> Env,
    /// See `FileEvaluation`.
    exact: bool,
    opened: RefCell<HashMap<String, Option<Rc<FileEvaluation<'a>>>>>,
}

impl<'a> Evaluations<'a> {
    pub fn new(
        files: &'a [TypedFileRecord],
        callables: &'a IndexedCallables<'a>,
        env_of: &'a dyn Fn(&TypedFileRecord) -> Env,
        exact: bool,
    ) -> Self {
        Self {
            files,
            callables,
            env_of,
            exact,
            opened: RefCell::default(),
        }
    }

    /// `None` for a language without evaluation.
    pub fn open(&self, file: &TypedFileRecord) -> Option<Rc<FileEvaluation<'a>>> {
        if let Some(opened) = self.opened.borrow().get(&file.file_path) {
            return opened.clone();
        }
        let env = (self.env_of)(file);
        let evaluation = FileEvaluation::new(file, self.callables, env, self.exact, self.files);
        let evaluation = evaluation.map(Rc::new);
        let mut opened = self.opened.borrow_mut();
        opened.insert(file.file_path.clone(), evaluation.clone());
        evaluation
    }

    /// What each of `functions`, hashes in `file`, sees of the objects that it can run on.
    pub fn objects_of(
        &self,
        file: &'a TypedFileRecord,
        functions: &[&str],
    ) -> HashMap<String, Vec<Object>> {
        self.open(file).map_or_else(HashMap::new, |evaluation| {
            let evaluator = evaluation.evaluator;
            evaluator.objects_of(file, functions, self.files, self)
        })
    }
}

impl Evaluate for Evaluations<'_> {
    fn function(&self, file: &TypedFileRecord, hash: &str) -> Option<ParsedCallable> {
        self.open(file)?.function(hash)
    }

    fn names_at(
        &self,
        file: &TypedFileRecord,
        function: &ParsedCallable,
        offset: Option<u32>,
        known: &Env,
    ) -> Env {
        let evaluation = self.open(file);
        evaluation.map_or_else(Env::new, |e| e.names_at(function, offset, known))
    }

    fn names_of(&self, file: &TypedFileRecord) -> Env {
        self.open(file).map_or_else(Env::new, |e| e.env.clone())
    }

    fn value(&self, file: &TypedFileRecord, expr: &Expr, names: &Env) -> Expr {
        let evaluation = self.open(file);
        evaluation.map_or(Expr::Empty, |e| e.value(expr, names))
    }
}
