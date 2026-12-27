//! The constructors that nobody writes: of dataclasses, named tuples and models.

use models::{Field, Parameter, ir::ast::Expr};
use statix::{objects::Env, python::parser::KEYWORD};

use super::{
    helpers::passed,
    names::Class,
    object_arguments::bind,
    object_values::{INIT, Values, field},
};

impl<'a> Values<'a, '_> {
    /// Runs the constructor that a dataclass or a model has from its annotated fields. Another one
    /// is not known: it can set any attribute to `args`.
    pub fn construct_from_fields(&self, class: Class<'a>, args: &[Expr], attributes: &mut Env) {
        let lineage = self.names.lineage(class);
        let mut classes = lineage.iter();
        if classes.any(|class| has_init(*class) || has_validator(*class)) {
            attributes.clear();
            return;
        }
        let mut parameters: Vec<Parameter> = Vec::new();
        for (file, class) in lineage.iter().rev() {
            let entity = file.entities.iter().find(|entity| entity.name == *class);
            for parameter in entity
                .into_iter()
                .flat_map(|e| &e.fields)
                .filter_map(annotated)
            {
                match parameters.iter_mut().find(|p| p.name == parameter.name) {
                    Some(inherited) => *inherited = parameter,
                    None => parameters.push(parameter),
                }
            }
        }
        // The order of a library is not known.
        let is_ordered = lineage.iter().all(|(file, class)| {
            let mut bases = file.declared_types.classes[*class].bases.iter();
            bases.all(|b| {
                b == "object" || b.ends_with("NamedTuple") || self.names.class(file, b).is_some()
            })
        });
        let is_keyword = |arg: &Expr| matches!(arg, Expr::StructLiteral { type_name, .. } if type_name.as_deref() == Some(KEYWORD));
        let is_read = is_ordered || args.iter().all(is_keyword);
        let Some(values) = passed(&parameters, args).filter(|_| is_read) else {
            attributes.clear();
            return;
        };
        let values = parameters.iter().zip(values);
        // One that is not passed has its value from the body of the class.
        for (parameter, value) in values.filter(|(_, value)| *value != Expr::Empty) {
            bind(attributes, &field(&parameter.name), value);
        }
    }
}

/// `field` as a parameter, if it is one of the generated constructor.
pub(super) fn annotated(field: &Field) -> Option<Parameter> {
    let is_name = field.name.chars().all(|c| c.is_alphanumeric() || c == '_');
    let datatype = field
        .datatype
        .clone()
        .filter(|t| is_name && !t.contains("ClassVar"))?;
    let value = field.initial_value.as_deref().unwrap_or_default();
    if value.replace(' ', "").contains("init=False") {
        return None;
    }
    Some(Parameter {
        name: field.name.clone(),
        datatype: Some(datatype),
        initial_value: field.initial_value.clone(),
    })
}

fn has_init((file, class): Class<'_>) -> bool {
    file.declared_types.classes[class]
        .methods
        .contains_key(INIT)
}

/// Can a method of a model change the values that the constructor gets?
fn has_validator((file, class): Class<'_>) -> bool {
    file.call_statements.iter().any(|call| {
        let call = &call.metadata;
        call.is_decorator
            && call.function_name.ends_with("validator")
            && call.enclosing_class_name.as_deref() == Some(class)
    })
}
