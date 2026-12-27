//! Calls of names that a library gives, although the project has functions of that name.

use models::ir::ast::Expr;
use statix::{
    callees::KEEPS_TEXT, expr::flatten_attr_to_dot_key, matcher::CallableMatcher,
    python::matcher::PythonCallableMatcher,
};

use super::{helpers::simple_name, names::Names, scope::Scope};

impl<'a> Names<'a> {
    /// Does the code show that a call of `name` on `object` runs none of the functions with that
    /// name? Only if an import from outside of the project gives the function or the object.
    pub fn is_foreign(&self, name: &str, object: Option<&Expr>, scope: &Scope<'a>) -> bool {
        let written = match object {
            None => name.to_string(),
            Some(Expr::Var(object)) => object.clone(),
            Some(Expr::Attr { object, field }) => flatten_attr_to_dot_key(object, field),
            Some(_) => return false,
        };
        let is_text_method = PythonCallableMatcher::new().text_method(name).is_some();
        let first = written.split('.').next().unwrap_or(&written);
        let file = scope.file;
        // Not an attribute, which the project can have set: `current_app.urls.find(n)`.
        let imports = file.imports.iter().filter(|i| i.codeword == written);
        let mut imports = imports.peekable();
        if imports.peek().is_none() || KEEPS_TEXT.contains(&name) || is_text_method {
            return false;
        }
        let callables = self.callables.get_or_init(|| {
            let all = self.files.iter().flat_map(|file| &file.callables);
            all.map(|callable| simple_name(&callable.metadata))
                .collect()
        });
        // A variable or parameter of any function in the file can hide the import.
        let is_bound = || {
            let mut parameters = file.callables.iter().flat_map(|c| &c.metadata.parameters);
            file.assignments
                .keys()
                .any(|key| key.variable_name == first)
                || parameters.any(|parameter| parameter.name == first)
        };
        callables.contains(name)
            && imports.all(|import| self.modules.leads_out(import, name))
            && !is_bound()
    }
}
