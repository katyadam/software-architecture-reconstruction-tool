//! What the body of a class gives the attributes of its objects, and what a pydantic
//! `BaseSettings` reads from the environment instead.

use models::ir::{ast::Expr, syntax::EnvField};
use statix::{env_lookup::deployed, objects::Env, python::parser::parse_expression};

use super::{
    names::Class,
    object_values::{INIT, Values, closed, field, typed},
};

impl<'a> Values<'a, '_> {
    /// The variables of the body of `class` and its bases, as attributes.
    pub fn class_body(&self, class: Class<'a>) -> Env {
        let mut attributes = Env::new();
        for (file, class) in self.names.lineage(class).into_iter().rev() {
            let declared = &file.declared_types.classes[class];
            let read = declared.environment.get(INIT).map_or(&[][..], |read| read);
            if declared.variables.is_empty() && read.is_empty() {
                continue;
            }
            let mut names = self.evaluate.names_of(file);
            for (name, source) in &declared.variables {
                let expr = parse_expression(source).unwrap_or_default();
                let value = typed(closed(self.evaluate.value(file, &expr, &names)));
                names.insert(name.clone(), value.clone());
                attributes.insert(field(name), value);
            }
            for EnvField {
                name, variables, ..
            } in read
            {
                if let Some(value) = deployed(&names, variables) {
                    let value = value.map(|value| Expr::Literal(value.to_string()));
                    attributes.insert(field(name), typed(value.unwrap_or_default()));
                }
            }
        }
        attributes
    }
}
