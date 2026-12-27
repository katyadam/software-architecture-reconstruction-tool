//! Which fields of a new object have the value that the call passes, not their default.

use models::{
    Entity, Parameter, ParsedCallable, Scope,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::python::parser::{KEYWORD, parse_expression};

use super::{generated_constructors::annotated, helpers::passed, object_values::INIT};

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
    let keywords: Option<Vec<_>> = args.iter().map(keyword).collect();
    let init = constructor(class, file);
    let parameters = match init {
        Some(init) => init.metadata.parameters.clone(),
        None => class.fields.iter().filter_map(annotated).collect(),
    };
    // A base class can have fields before the own ones.
    let is_ordered = init.is_some() || !has_unread_base(class, file);
    let mut names = match keywords {
        Some(keywords) => keywords,
        None if is_ordered => given(parameters, &args),
        None => parameters.into_iter().map(|p| p.name).collect(),
    };
    let set = init.map(|init| set_from(init, file, &names));
    names.extend(set.unwrap_or_default());
    names
}

/// The name of a keyword argument; none for `**args`.
fn keyword(arg: &Expr) -> Option<String> {
    match arg {
        Expr::StructLiteral { type_name, fields } if type_name.as_deref() == Some(KEYWORD) => {
            let (name, _) = fields.first()?;
            Some(name.clone()).filter(|name| !name.is_empty())
        }
        _ => None,
    }
}

/// The names of the `parameters` that `args` give a value, all if that is not known.
fn given(mut parameters: Vec<Parameter>, args: &[Expr]) -> Vec<String> {
    for parameter in &mut parameters {
        parameter.initial_value = Some("None".to_string());
    }
    let some = || Expr::Literal("passed".to_string());
    let args = args.iter().map(|arg| match arg {
        Expr::StructLiteral { type_name, fields } if type_name.as_deref() == Some(KEYWORD) => {
            let fields = fields.iter().map(|(name, _)| (name.clone(), some()));
            Expr::StructLiteral {
                type_name: type_name.clone(),
                fields: fields.collect(),
            }
        }
        _ => some(),
    });
    let args: Vec<_> = args.collect();
    let values = passed(&parameters, &args);
    let values = values.unwrap_or_else(|| vec![some(); parameters.len()]);
    let given = parameters.into_iter().zip(values);
    given
        .filter(|(_, value)| *value != Expr::Empty)
        .map(|(parameter, _)| parameter.name)
        .collect()
}

/// The attributes that the constructor `init` sets to something made of the parameters `names`,
/// also through a variable.
fn set_from(init: &ParsedCallable, file: &TypedFileRecord, names: &[String]) -> Vec<String> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let header = &init.metadata.name;
    let own = |scope: &Scope| matches!(scope, Scope::Function(name) if name.starts_with(header));
    let mut names = names.to_vec();
    loop {
        let is_made = |source: &str| {
            let mut words = source.split(|c| !is_part(c));
            words.any(|word| names.iter().any(|name| name == word))
        };
        let set = file.assignments.iter();
        let set = set.filter(|(key, value)| own(&key.scope) && is_made(&value.value));
        let set = set.map(|(key, _)| key.variable_name.clone());
        let new: Vec<_> = set.filter(|name| !names.contains(name)).collect();
        if new.is_empty() {
            break;
        }
        names.extend(new);
    }
    let fields = names.iter().filter_map(|name| name.strip_prefix("self."));
    fields.map(str::to_string).collect()
}

/// The constructor that `class` declares.
fn constructor<'a>(class: &Entity, file: &'a TypedFileRecord) -> Option<&'a ParsedCallable> {
    let declared = file.declared_types.classes.get(&class.name)?;
    let hash = declared.methods.get(INIT)?.last()?;
    file.callables.iter().find(|c| c.metadata.hash == *hash)
}

fn has_unread_base(class: &Entity, file: &TypedFileRecord) -> bool {
    let declared = file.declared_types.classes.get(&class.name);
    let mut bases = declared.iter().flat_map(|declared| &declared.bases);
    bases.any(|base| base != "object" && !base.ends_with("NamedTuple"))
}
