//! Which objects a method runs on, and what their attributes are: `self.x` gets its value in the
//! constructor, in the body of the class or in another method.

use std::{collections::HashMap, rc::Rc};

use models::{
    ParsedCallStatement, ParsedCallable,
    ir::{
        ast::Expr,
        origins::{Files, add},
        project::TypedFileRecord,
    },
};
use statix::{
    objects::{Env, Evaluate, FindObjects, MadeObject, Object},
    or_value::PASSED,
    python::parser::{KEYWORD, parse_expression},
    symbolic::{has_text, is_none, leaves},
};

use super::{
    made_objects::is_bound_in,
    maker_arguments::Passed,
    names::Class,
    object_index::Objects,
    object_values::{MAX_CHAIN, Made, Values},
    scope::Scope,
};
use crate::extraction::module::MODULE_CALLABLE_NAME;

/// How many objects are followed that make each other.
const MAX_MAKERS: usize = 3;

impl<'a> FindObjects<'a> for Objects<'a> {
    /// The names that each of `functions`, hashes in `file`, sees: once per kind of object that it
    /// can run on, as the values of two objects do not belong together.
    fn objects_of(
        &self,
        file: &'a TypedFileRecord,
        functions: &[&str],
        with_arguments: bool,
        is_blank: bool,
        evaluate: &dyn Evaluate,
    ) -> HashMap<String, Vec<MadeObject>> {
        let values = Values {
            names: &self.names,
            files: self.files,
            setters: &self.setters,
            evaluate,
        };
        let finder = Finder {
            values,
            objects: self,
            is_blank,
        };
        let mut known_files = self.class_variables.borrow_mut();
        let of_classes = known_files.entry(std::ptr::from_ref(file));
        let of_classes = of_classes.or_insert_with(|| finder.class_variables(file));
        let mut objects = HashMap::new();
        for hash in functions {
            objects.entry(hash.to_string()).or_insert_with(|| {
                let mut found = Vec::new();
                for (mut names, origins) in finder.seen_by(file, hash, MAX_MAKERS) {
                    if with_arguments {
                        finder.add_arguments(file, hash, &mut names);
                    }
                    let mut object = known(names);
                    object.extend(of_classes.clone());
                    add(&mut found, object, origins);
                }
                found
            });
        }
        objects
    }
}

/// Those of `names` whose values are all known. `None` is no text, so it hides no other value.
fn known(names: Env) -> Object {
    let text = |value: &Expr| match value {
        Expr::Literal(text) if has_text(value) => Some(text.clone()),
        _ => None,
    };
    let texts = |value: &Expr| {
        let values = leaves(value).into_iter().filter(|value| !is_none(value));
        let texts = values.map(text).collect::<Option<Vec<_>>>();
        texts.filter(|texts| !texts.is_empty())
    };
    let names = names.into_iter();
    names
        .filter_map(|(name, (_, value))| Some((name, texts(&value)?)))
        .collect()
}

pub(super) struct Finder<'a, 'e> {
    pub values: Values<'a, 'e>,
    pub objects: &'e Objects<'a>,
    /// See [`FindObjects::objects_of`].
    pub is_blank: bool,
}

impl<'a> Finder<'a, '_> {
    /// What the function `hash` of `file` sees of each object that it can run on, and of the
    /// others that have a name there. With the files that make the first one.
    pub fn seen_by(&self, file: &'a TypedFileRecord, hash: &str, depth: usize) -> Passed<Env> {
        let own = self.own_seen_by(file, hash, depth).into_iter();
        own.map(|(own, origins)| (self.with_named(file, hash, own), origins))
            .collect()
    }

    /// `own` and the attributes of the objects that have a name in the function `hash`.
    fn with_named(&self, file: &'a TypedFileRecord, hash: &str, mut own: Env) -> Env {
        let mut named = self.values.module_objects(file);
        let mut callables = file.callables.iter();
        let function = callables.find(|c| c.metadata.hash == hash);
        let function = function.filter(|f| f.metadata.name != MODULE_CALLABLE_NAME);
        let around = std::iter::successors(function, |f| Some(function_around(file, f)?.0));
        let around: Vec<_> = around.collect();
        for function in around.into_iter().rev() {
            named.retain(|name, _| !is_bound_in(function, name));
            let of = &function.metadata.hash;
            let Some(function) = self.values.evaluate.function(file, of) else {
                continue;
            };
            let mut known = named.clone();
            known.extend(own.clone());
            for parameter in &function.metadata.parameters {
                known.entry(parameter.name.clone()).or_default();
            }
            named.extend(self.values.objects_in(file, function, &known, MAX_CHAIN));
        }
        own.extend(named);
        own
    }

    /// Adds the objects that the function `hash` makes in its calls to `names`, what it sees.
    fn add_arguments(&self, file: &'a TypedFileRecord, hash: &str, names: &mut Env) {
        let Some(function) = self.values.evaluate.function(file, hash) else {
            return;
        };
        let mut known = names.clone();
        for parameter in &function.metadata.parameters {
            known.entry(parameter.name.clone()).or_default();
        }
        names.extend((self.values).objects_in_calls(file, &function, &known));
    }

    /// The attributes of each object that the function `hash` of `file` can run on, in a
    /// constructor also its parameters. One without names if it is in no class.
    fn own_seen_by(&self, file: &'a TypedFileRecord, hash: &str, depth: usize) -> Passed<Env> {
        let method = method_around(file, hash);
        let class = method.and_then(|method| {
            let scope = Scope::of_caller(file, &method.metadata.hash);
            Some((method, scope.class?))
        });
        let (Some((method, class)), true) = (class, depth > 0) else {
            return vec![(Env::new(), vec![Files::new()])];
        };
        let subclasses = self.objects.subclasses(class);
        let subclasses = subclasses.iter().copied();
        let mut classes: Vec<_> = subclasses
            .filter(|c| self.values.runs(*c, method))
            .collect();
        classes.push(class);
        self.objects.retain_existing(&mut classes);
        if classes.is_empty() {
            classes.push(class);
        }
        let made: Vec<_> = classes.into_iter().map(|c| self.made(c, depth)).collect();
        let made: Vec<_> = made.iter().flat_map(|made| made.iter().cloned()).collect();
        if made.is_empty() {
            return vec![(Env::new(), vec![Files::new()])];
        }
        let made = made.into_iter().map(|(made, origins)| {
            let mut names = made.attributes;
            let mut arguments = made.arguments.into_iter();
            if let Some((_, own)) = arguments.find(|(of, _)| of == hash) {
                names.extend(own);
            }
            (names, origins)
        });
        made.collect()
    }

    /// The objects of exactly `class`. If no call is known to make one, it has the defaults.
    fn made(&self, class: Class<'a>, depth: usize) -> Rc<Passed<Made>> {
        let key = ((std::ptr::from_ref(class.0), class.1), depth, self.is_blank);
        if let Some(made) = self.objects.made.borrow().get(&key) {
            return made.clone();
        }
        let made = Rc::new(self.find_made(class, depth));
        self.objects.made.borrow_mut().insert(key, made.clone());
        made
    }

    fn find_made(&self, class: Class<'a>, depth: usize) -> Passed<Made> {
        let makers = self.objects.makers(class);
        let mut made = Vec::new();
        for (file, call) in makers.iter() {
            // The class method can be one that `class` inherits.
            let own = (call.metadata.function_name == "cls").then_some(class);
            for (mut args, mut origins) in self.arguments((file, call), own, depth - 1) {
                if self.is_blank {
                    args = args.into_iter().map(blank).collect();
                }
                if own.is_some() {
                    for files in &mut origins {
                        files.insert(class.0.file_path.clone());
                    }
                }
                let object = self.values.object(class, Some(&args), MAX_CHAIN);
                add(&mut made, object, origins);
            }
        }
        if makers.is_empty() {
            let object = self.values.object(class, None, MAX_CHAIN);
            add(&mut made, object, vec![[class.0.file_path.clone()].into()]);
        }
        let mut related: Vec<_> = self.values.names.lineage(class);
        related.extend(makers.iter().map(|(file, _)| (*file, "")));
        for (object, _) in &mut made {
            self.values
                .forget_assigned(&mut object.attributes, &related);
        }
        made
    }

    /// `C.x` for each class that `file` can name.
    fn class_variables(&self, file: &'a TypedFileRecord) -> Object {
        let own = file.declared_types.classes.keys();
        let imported = file.imports.iter().map(|import| &import.codeword);
        let mut object = Object::new();
        for name in own.chain(imported) {
            let Some(class) = self.values.names.class(file, name) else {
                continue;
            };
            let mut variables = self.values.class_body(class, MAX_CHAIN);
            self.values.forget_unsure(class, &mut variables);
            let related = self.values.names.lineage(class);
            self.values.forget_assigned(&mut variables, &related);
            let variables = known(variables).into_iter();
            object.extend(variables.map(|(key, texts)| {
                let variable = key.split_once('.').map_or("", |(_, variable)| variable);
                (format!("{name}.{variable}"), texts)
            }));
        }
        object
    }
}

/// The argument `value` of a call as if it was not known. Without a value the default counts.
fn blank(value: Expr) -> Expr {
    match value {
        value if is_none(&value) => value,
        Expr::StructLiteral { type_name, fields } if type_name.as_deref() == Some(KEYWORD) => {
            let fields = fields.into_iter();
            Expr::StructLiteral {
                type_name,
                fields: fields.map(|(name, v)| (name, blank(v))).collect(),
            }
        }
        _ => Expr::Var(PASSED.to_string()),
    }
}

/// The function `hash`, or the outermost one around it.
pub(super) fn method_around<'a>(
    file: &'a TypedFileRecord,
    hash: &str,
) -> Option<&'a ParsedCallable> {
    let mut callables = file.callables.iter();
    let function = callables.find(|c| c.metadata.hash == hash)?;
    // Equal texts can contain each other's hash only by a longer text.
    std::iter::successors(Some(function), |inner| {
        Some(function_around(file, inner)?.0)
    })
    .last()
}

/// The function around `inner`, and the variables that `inner` reads there.
pub(super) fn function_around<'a>(
    file: &'a TypedFileRecord,
    inner: &ParsedCallable,
) -> Option<(&'a ParsedCallable, &'a [String])> {
    file.callables.iter().find_map(|outer| {
        let mut nested = outer.ast.nested.iter();
        let nested = nested.find(|n| n.hash == inner.metadata.hash)?;
        Some((outer, &nested.captured[..]))
    })
}

/// The variables that `function` reads from the functions around it, if those have parameters.
pub(super) fn passed_from_outside<'a>(
    file: &'a TypedFileRecord,
    function: &ParsedCallable,
) -> &'a [String] {
    let Some((outer, captured)) = function_around(file, function) else {
        return &[];
    };
    let mut around =
        std::iter::successors(Some(outer), |inner| Some(function_around(file, inner)?.0));
    let has_parameters = around.any(|f| f.metadata.parameters.iter().any(|p| p.name != "self"));
    if has_parameters { captured } else { &[] }
}

/// The calls in the function `hash` of `file`.
pub(super) fn calls_in<'a>(
    file: &'a TypedFileRecord,
    hash: &str,
) -> impl Iterator<Item = &'a ParsedCallStatement> {
    let calls = file.call_statements.iter();
    calls.filter(move |c| c.metadata.enclosing_function_hash.as_deref() == Some(hash))
}

/// The arguments of `call`, not evaluated. `*args` are a keyword without a name, as in the parser.
pub(super) fn arguments_of(call: &ParsedCallStatement) -> Vec<Expr> {
    let arguments = call.metadata.arguments.iter();
    let arguments = arguments.map(|argument| {
        let (name, value) = (&argument.assigned_variable, argument.value.trim());
        let is_splat = value.starts_with('*');
        let value = parse_expression(value).unwrap_or_default();
        if name.is_empty() && !is_splat {
            return value;
        }
        Expr::StructLiteral {
            type_name: Some(KEYWORD.to_string()),
            fields: vec![(name.clone(), value)],
        }
    });
    arguments.collect()
}
