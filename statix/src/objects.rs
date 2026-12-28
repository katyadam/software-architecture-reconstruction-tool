//! What an extractor needs to find the values that the fields of an object can have.

use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use models::{
    ParsedCallable,
    ir::{ast::Expr, origins::Files, project::TypedFileRecord},
};

/// Names with their types and values.
pub type Env = HashMap<String, (Option<String>, Expr)>;

/// The texts that each name can stand for in a function that runs on one object. Values of two
/// objects are never in one: they do not belong together.
pub type Object = BTreeMap<String, Vec<String>>;

/// An object, and each set of files that makes it.
pub type MadeObject = (Object, Vec<Files>);

/// Name for the object that the argument `source` of the call at `offset` makes: `load(Conf(url))`.
pub fn argument_name(source: &str, offset: u32) -> String {
    format!("{source}@{offset}")
}

/// Finds the objects that the functions of a project can run on.
pub trait FindObjects<'a> {
    /// The names that each of `functions`, hashes in `file`, sees of them: once per kind.
    /// `with_arguments`: also of those that it makes in calls, by [`argument_name`]. `is_blank`: as
    /// if the values that calls pass to the constructors were not known.
    fn objects_of(
        &self,
        file: &'a TypedFileRecord,
        functions: &[&str],
        with_arguments: bool,
        is_blank: bool,
        evaluate: &dyn Evaluate,
    ) -> HashMap<String, Vec<MadeObject>>;
}

/// Evaluates the code of any file of the project.
pub trait Evaluate {
    /// The function `hash` of `file`, with the calls of helpers bound.
    fn function(&self, file: &TypedFileRecord, hash: &str) -> Option<ParsedCallable>;

    /// The names that `function` of `file` sees `offset` bytes after its start, or at its end.
    /// `known`: values from before, also of parameters.
    fn names_at(
        &self,
        file: &TypedFileRecord,
        function: &ParsedCallable,
        offset: Option<u32>,
        known: &Env,
    ) -> Rc<Env>;

    /// The names that the module `file` itself sees.
    fn names_of(&self, file: &TypedFileRecord) -> Env;

    /// The value of `expr` in `file` where the names have the values in `names`.
    fn value(&self, file: &TypedFileRecord, expr: &Expr, names: &Env) -> Expr;

    /// What `find` gives for `key`, a file and what is looked for there, found once for all
    /// files. Empty while it is being found: files can need each other, and
    /// what is found from that is not kept.
    fn once(&self, key: (&str, &'static str), find: &dyn Fn() -> Env) -> Env;

    /// Is `once` looking for something? What is evaluated meanwhile can lack it.
    fn is_finding(&self) -> bool;
}
