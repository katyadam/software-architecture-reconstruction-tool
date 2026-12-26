//! Which fields of a new object have the value that the call passes, not their default.

use models::{
    Entity, Parameter,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::python::parser::{KEYWORD, parse_expression};

use super::{helpers::passed, object_values::INIT};

/// Those of `class`, declared in `file`, where `source` can make the object with a class `name`.
pub(crate) fn passed_fields(
    class: &Entity,
    file: &TypedFileRecord,
    (name, source): (&str, &str),
) -> Vec<String> {
    let args = match parse_expression(source) {
        Some(Expr::Call {
            name: called, args, ..
        }) if called == name => args,
        _ => return vec![],
    };
    let mut parameters = parameters_of(class, file);
    for parameter in &mut parameters {
        parameter.initial_value = Some("None".to_string());
    }
    let some = || Expr::Literal("passed".to_string());
    let keyword = |arg: &Expr| match arg {
        Expr::StructLiteral { type_name, fields } if type_name.as_deref() == Some(KEYWORD) => {
            let name = fields.first().map(|(name, _)| name.clone());
            name.filter(|name| !name.is_empty())
        }
        _ => None,
    };
    let given = args.iter().map(|arg| match keyword(arg) {
        Some(name) => Expr::StructLiteral {
            type_name: Some(KEYWORD.to_string()),
            fields: vec![(name, some())],
        },
        None => some(),
    });
    let has_splat = args.iter().any(|arg| {
        matches!(arg, Expr::StructLiteral { type_name, .. } if type_name.as_deref() == Some(KEYWORD))
            && keyword(arg).is_none()
    });
    let values = passed(&parameters, &given.collect::<Vec<_>>()).filter(|_| !has_splat);
    let names = parameters.into_iter().map(|parameter| parameter.name);
    match values {
        Some(values) => {
            let names = names.zip(values);
            let given = names.filter(|(_, value)| *value != Expr::Empty);
            given.map(|(name, _)| name).collect()
        }
        // It is known only which keywords there are.
        None => match args.iter().map(keyword).collect::<Option<Vec<_>>>() {
            Some(keywords) => keywords,
            None => names.collect(),
        },
    }
}

/// The parameters of the constructor, for a generated one the fields.
fn parameters_of(class: &Entity, file: &TypedFileRecord) -> Vec<Parameter> {
    let declared = file.declared_types.classes.get(&class.name);
    let init = declared.and_then(|declared| declared.methods.get(INIT)?.last());
    let mut callables = file.callables.iter();
    match init.and_then(|hash| callables.find(|c| c.metadata.hash == *hash)) {
        Some(init) => init.metadata.parameters.clone(),
        None => {
            let fields = class.fields.iter().map(|field| Parameter {
                name: field.name.clone(),
                datatype: None,
                initial_value: None,
            });
            fields.collect()
        }
    }
}
