//! Objects that code hands on: `C(Conf(..))`, `self.conf = conf` and `conf or Conf(..)`.

use models::{
    ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{
    expr::flatten_attr_to_dot_key,
    objects::{Env, argument_name},
    or_value::{IF_CALL, OR_CALL, PASSED, is_flag},
    python::parser::{AWAIT_CALL, ENTERED, KEYWORD, parse_expression},
    symbolic::is_none,
};

use super::{
    helpers::passed,
    names::Class,
    object_values::{MAX_CHAIN, Values, closed, typed},
    returned_objects::one_object,
    scope::Scope,
};
use crate::extraction::module::MODULE_CALLABLE_NAME;

/// Type name of a known object, a struct literal with its attributes: `base` or `api.base`.
pub(super) const OBJECT: &str = "$object";

impl<'a> Values<'a, '_> {
    /// The object that `expr` in `scope` gives, where the names have the values in `names`. `None`
    /// if nothing is known about its attributes. `left`: see [`Values::object`].
    pub fn object_in(
        &self,
        scope: &Scope<'a>,
        expr: &Expr,
        names: &Env,
        left: usize,
    ) -> Option<Expr> {
        match expr {
            Expr::Call { name, args, .. } if name == OR_CALL => {
                for side in args {
                    let object = self.object_in(scope, side, names, left);
                    // Only a known `None` leads to the next one.
                    let is_false = || is_none(&self.evaluate.value(scope.file, side, names));
                    if object.is_some() || !is_false() {
                        return object;
                    }
                }
                None
            }
            Expr::Call { name, args, .. } if name == IF_CALL => {
                let sides = args.iter().map(|side| {
                    let object = self.object_in(scope, side, names, left);
                    let is_object = || !self.names.classes_of(side, scope).is_empty();
                    (object, is_object)
                });
                one_object(sides)
            }
            Expr::Call { name, args, .. } if name == AWAIT_CALL => {
                self.object_in(scope, args.first()?, names, left)
            }
            Expr::Call { args, .. } => {
                let Some(class) = self.names.class_made_by(scope, expr) else {
                    return self.returned_object(scope, expr, names, left);
                };
                self.new_object(scope, class, args, names, left)
            }
            Expr::StructLiteral { type_name, .. } if type_name.as_deref() == Some(ENTERED) => {
                self.returned_object(scope, expr, names, left)
            }
            Expr::Var(name) => attributes_of(name, names),
            Expr::Attr { object, field } => {
                attributes_of(&flatten_attr_to_dot_key(object, field), names)
            }
            _ => None,
        }
    }

    /// The object of `class` that a call with `args` in `scope` makes.
    fn new_object(
        &self,
        scope: &Scope<'a>,
        class: Class<'a>,
        args: &[Expr],
        names: &Env,
        left: usize,
    ) -> Option<Expr> {
        // Objects in objects: fewer each time, as one can make several.
        let left = left / 4;
        let args = self.arguments(scope, args.to_vec(), names, left);
        let mut attributes = self.object(class, Some(&args), left).attributes;
        let mut related = self.names.lineage(class);
        related.push((scope.file, ""));
        self.forget_assigned(&mut attributes, &related);
        // A flag is often only the default of a setting: it must not decide on a branch.
        attributes.retain(|_, (_, value)| !is_flag(value));
        attributes_of("self", &attributes)
    }

    /// The objects that `function` of `file` makes in the arguments of its calls, and those that
    /// it calls a method of right away, by [`argument_name`]. `known`: what it sees from before.
    pub fn objects_in_calls(
        &self,
        file: &'a TypedFileRecord,
        function: &ParsedCallable,
        known: &Env,
    ) -> Env {
        let mut objects = Env::new();
        let own = &function.metadata.hash;
        let is_module = function.metadata.name == MODULE_CALLABLE_NAME;
        let calls = file.call_statements.iter().filter(|call| {
            let around = call.metadata.enclosing_function_hash.as_ref();
            around.map_or(is_module, |around| around == own)
        });
        let scope = Scope::inside(file, own);
        for call in calls {
            let arguments = call.metadata.arguments.iter().map(|a| a.value.trim());
            let receiver = call.metadata.function_name.rsplit_once('.');
            for source in arguments.chain(receiver.map(|(object, _)| object.trim_end())) {
                if !source.ends_with(')') {
                    continue;
                }
                let expr = parse_expression(source).unwrap_or_default();
                if self.names.classes_of(&expr, &scope).is_empty() {
                    continue;
                }
                let names = self
                    .evaluate
                    .names_at(file, function, Some(call.offset()), known);
                if let Some(object) = self.object_in(&scope, &expr, &names, MAX_CHAIN) {
                    let name = argument_name(source, call.offset());
                    objects.extend(attributes_as(&name, object));
                }
            }
        }
        objects
    }

    /// The value of each parameter of `callable`.
    pub fn parameters(
        &self,
        file: &'a TypedFileRecord,
        callable: &ParsedCallable,
        args: Option<&[Expr]>,
        left: usize,
    ) -> Env {
        let parameters = &callable.metadata.parameters;
        let default = |source: &Option<String>| {
            let expr = source.as_deref().and_then(parse_expression);
            expr.map_or(Expr::Empty, |expr| {
                let names = self.names_of(file, std::slice::from_ref(&expr));
                let object = self.object_in(&Scope::of_module(file), &expr, &names, left);
                object.unwrap_or_else(|| closed(self.evaluate.value(file, &expr, &names)))
            })
        };
        let values = match args {
            None => Some(vec![Expr::Empty; parameters.len()]),
            Some(args) => passed(parameters, args),
        };
        let unknown = || vec![Expr::Var(PASSED.to_string()); parameters.len()];
        let values = values.unwrap_or_else(unknown).into_iter();
        let values = values.zip(parameters).filter(|(_, p)| p.name != "self");
        let mut known = Env::new();
        for (value, parameter) in values {
            let value = match value {
                Expr::Empty => default(&parameter.initial_value),
                value => value,
            };
            bind(&mut known, &parameter.name, value);
        }
        known
    }

    /// The names of the module `file` for `exprs`, with its objects if one of them can name
    /// one.
    pub fn names_of(&self, file: &'a TypedFileRecord, exprs: &[Expr]) -> Env {
        let mut names = self.evaluate.names_of(file);
        let is_text = |expr: &Expr| matches!(expr, Expr::Literal(_) | Expr::Empty);
        if !exprs.iter().all(is_text) {
            names.extend(self.module_objects(file));
        }
        names
    }

    /// The values of `args`, those of a call in `scope`, where the names have those in `names`.
    /// `left`: see [`Values::object`].
    pub fn arguments(
        &self,
        scope: &Scope<'a>,
        args: Vec<Expr>,
        names: &Env,
        left: usize,
    ) -> Vec<Expr> {
        let text = |expr: &Expr| match closed(self.evaluate.value(scope.file, expr, names)) {
            Expr::Empty => Expr::Var(PASSED.to_string()),
            value => value,
        };
        let value = |expr: &Expr| {
            let object = self.object_in(scope, expr, names, left);
            object.unwrap_or_else(|| text(expr))
        };
        let arguments = args.into_iter().map(|argument| match argument {
            Expr::StructLiteral { type_name, fields } if type_name.as_deref() == Some(KEYWORD) => {
                let fields = fields.into_iter().map(|(name, v)| (name, value(&v)));
                Expr::StructLiteral {
                    type_name,
                    fields: fields.collect(),
                }
            }
            argument => value(&argument),
        });
        arguments.collect()
    }
}

/// Gives `name` in `names` the value `value`, also an object.
pub(super) fn bind(names: &mut Env, name: &str, value: Expr) {
    names.retain(|other, _| attribute(name, other).is_none());
    match is_object(&value) {
        true => {
            names.insert(name.to_string(), typed(Expr::Var(PASSED.to_string())));
            names.extend(attributes_as(name, value));
        }
        false => {
            names.insert(name.to_string(), typed(value));
        }
    }
}

/// The attributes of `object`, which is called `name`.
pub(super) fn attributes_as(name: &str, object: Expr) -> Env {
    let Expr::StructLiteral { fields, .. } = object else {
        return Env::new();
    };
    let fields = fields.into_iter();
    fields
        .map(|(attribute, value)| (format!("{name}.{attribute}"), typed(value)))
        .collect()
}

fn is_object(value: &Expr) -> bool {
    matches!(value, Expr::StructLiteral { type_name, .. } if type_name.as_deref() == Some(OBJECT))
}

/// `api.base` of `conf.api.base`, for `conf`.
fn attribute<'n>(object: &str, name: &'n str) -> Option<&'n str> {
    name.strip_prefix(object)?.strip_prefix('.')
}

/// The object `name`, if `names` have attributes of it.
fn attributes_of(name: &str, names: &Env) -> Option<Expr> {
    let fields = names.iter().filter_map(|(other, (_, value))| {
        Some((attribute(name, other)?.to_string(), closed(value.clone())))
    });
    let mut fields: Vec<_> = fields.collect();
    fields.sort_by(|(a, _), (b, _)| a.cmp(b));
    (!fields.is_empty()).then(|| Expr::StructLiteral {
        type_name: Some(OBJECT.to_string()),
        fields,
    })
}
