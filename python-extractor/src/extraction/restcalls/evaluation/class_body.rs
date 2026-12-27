//! What the body of a class gives the attributes of its objects, and what a pydantic
//! `BaseSettings` reads from the environment instead.

use models::ir::{ast::Expr, syntax::EnvField};
use statix::{env_lookup::deployed, objects::Env, python::parser::parse_expression};

use super::{
    names::Class,
    object_arguments::bind,
    object_values::{INIT, Values, closed, field, typed},
    scope::Scope,
};

impl<'a> Values<'a, '_> {
    /// The variables of the body of `class` and its bases, as attributes. `left`: see
    /// [`Values::object`].
    pub fn class_body(&self, class: Class<'a>, left: usize) -> Env {
        let mut attributes = Env::new();
        for (file, class) in self.names.lineage(class).into_iter().rev() {
            let declared = &file.declared_types.classes[class];
            let read = declared.environment.get(INIT).map_or(&[][..], |read| read);
            if declared.variables.is_empty() && read.is_empty() {
                continue;
            }
            let sources = declared.variables.iter().map(|(_, source)| source);
            let values = sources.map(|source| parse_expression(source).unwrap_or_default());
            let values: Vec<_> = values.collect();
            let mut names = self.names_of(file, &values);
            for ((name, _), expr) in declared.variables.iter().zip(&values) {
                let object = self.object_in(&Scope::of_module(file), expr, &names, left);
                let text = || closed(self.evaluate.value(file, expr, &names));
                let value = object.unwrap_or_else(text);
                bind(&mut names, name, value.clone());
                bind(&mut attributes, &field(name), value);
            }
            for EnvField {
                name, variables, ..
            } in read
            {
                if let Some(value) = deployed(&names, variables, attributes.get(&field(name))) {
                    let value = value.map(|value| Expr::Literal(value.to_string()));
                    attributes.insert(field(name), typed(value.unwrap_or_default()));
                }
            }
        }
        attributes
    }
}
