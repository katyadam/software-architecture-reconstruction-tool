//! Which objects a method runs on, and what their attributes are: `self.x` gets its value in the
//! constructor, in the body of the class or in another method.

use std::collections::HashMap;

use models::{
    ParsedCallStatement, ParsedCallable,
    ir::{
        ast::Expr,
        origins::{Files, add},
        project::TypedFileRecord,
    },
};
use statix::{
    objects::{Env, Evaluate, MadeObject, Object},
    or_value::PASSED,
    python::parser::{KEYWORD, parse_expression},
    symbolic::{has_text, is_none, leaves},
};

use super::{
    made_objects::is_bound_in,
    names::{Class, Names, is_same},
    object_values::{MAX_CHAIN, Made, Values, typed},
    scope::Scope,
};
use crate::extraction::module::MODULE_CALLABLE_NAME;

/// How many objects are followed that make each other.
const MAX_MAKERS: usize = 3;

/// A call that makes an object, and the file it is in.
type Maker<'a> = (&'a TypedFileRecord, &'a ParsedCallStatement);

/// The names that each of `functions`, hashes in `file`, sees: once per kind of object that it
/// can run on, as the values of two objects do not belong together.
pub fn objects_of<'a>(
    file: &'a TypedFileRecord,
    functions: &[&str],
    files: &'a [TypedFileRecord],
    evaluate: &dyn Evaluate,
) -> HashMap<String, Vec<MadeObject>> {
    let values = Values {
        names: Names::new(files),
        files,
        evaluate,
    };
    let finder = Finder { values };
    let of_classes = finder.class_variables(file);
    let mut objects = HashMap::new();
    for hash in functions {
        objects.entry(hash.to_string()).or_insert_with(|| {
            let mut found = Vec::new();
            for (names, origins) in finder.seen_by(file, hash, MAX_MAKERS) {
                let mut object = known(names);
                object.extend(of_classes.clone());
                add(&mut found, object, origins);
            }
            found
        });
    }
    objects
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

struct Finder<'a, 'e> {
    values: Values<'a, 'e>,
}

impl<'a> Finder<'a, '_> {
    /// What the function `hash` of `file` sees of each object that it can run on, and of the
    /// others that have a name there. With the files that make the first one.
    fn seen_by(
        &self,
        file: &'a TypedFileRecord,
        hash: &str,
        depth: usize,
    ) -> Vec<(Env, Vec<Files>)> {
        let own = self.own_seen_by(file, hash, depth).into_iter();
        own.map(|(own, origins)| (self.with_named(file, hash, own), origins))
            .collect()
    }

    /// `own` and the attributes of the objects that have a name in the function `hash`.
    fn with_named(&self, file: &'a TypedFileRecord, hash: &str, mut own: Env) -> Env {
        let mut named = self.values.module_objects(file);
        let mut callables = file.callables.iter();
        let function = callables.find(|c| c.metadata.hash == hash);
        let is_module = |f: &&ParsedCallable| f.metadata.name == MODULE_CALLABLE_NAME;
        let function = function.filter(|f| !is_module(f));
        let around = std::iter::successors(function, |f| Some(function_around(file, f)?.0));
        let around: Vec<_> = around.collect();
        for function in around.into_iter().rev() {
            named.retain(|name, _| !is_bound_in(function, name));
            let hash = &function.metadata.hash;
            let Some(function) = self.values.evaluate.function(file, hash) else {
                continue;
            };
            let mut known = named.clone();
            known.extend(own.clone());
            for parameter in &function.metadata.parameters {
                known.entry(parameter.name.clone()).or_default();
            }
            named.extend(self.values.objects_in(file, function, &known));
        }
        own.extend(named);
        own
    }

    /// The attributes of each object that the function `hash` of `file` can run on, in a
    /// constructor also its parameters. One without names if it is in no class.
    fn own_seen_by(
        &self,
        file: &'a TypedFileRecord,
        hash: &str,
        depth: usize,
    ) -> Vec<(Env, Vec<Files>)> {
        let method = method_around(file, hash);
        let class = method.and_then(|method| {
            let scope = Scope::of_caller(file, &method.metadata.hash);
            Some((method, scope.class?))
        });
        let (Some((method, class)), true) = (class, depth > 0) else {
            return vec![(Env::new(), vec![Files::new()])];
        };
        let subclasses = self.subclasses(class).into_iter();
        let mut classes: Vec<_> = subclasses
            .filter(|c| self.values.runs(*c, method))
            .collect();
        classes.push(class);
        // An abstract class: nobody makes it, but its subclasses.
        classes.retain(|c| !self.makers(*c).is_empty() || self.subclasses(*c).is_empty());
        if classes.is_empty() {
            classes.push(class);
        }
        let made = classes.into_iter().flat_map(|c| self.made(c, depth));
        let made = made.map(|(made, origins)| {
            let mut names = made.attributes;
            let mut arguments = made.arguments.into_iter();
            if let Some((_, own)) = arguments.find(|(of, _)| of == hash) {
                names.extend(own);
            }
            (names, origins)
        });
        made.collect()
    }

    fn subclasses(&self, class: Class<'a>) -> Vec<Class<'a>> {
        let all = self.files_beside(class).flat_map(|file| {
            let classes = file.declared_types.classes.iter();
            let derived = classes.filter(|(_, declared)| !declared.bases.is_empty());
            derived.map(move |(name, _)| (file, name.as_str()))
        });
        all.filter(|other| !is_same(*other, class))
            .filter(|other| {
                let mut lineage = self.values.names.lineage(*other).into_iter();
                lineage.any(|base| is_same(base, class))
            })
            .collect()
    }

    /// The objects of exactly `class`. If no call is known to make one, it has the defaults.
    fn made(&self, class: Class<'a>, depth: usize) -> Vec<(Made, Vec<Files>)> {
        let makers = self.makers(class);
        let mut made = Vec::new();
        for (file, call) in &makers {
            for (args, mut origins) in self.arguments(file, call, depth - 1) {
                // The class method can be one that `class` inherits.
                if call.metadata.function_name == "cls" {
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

    /// All files, but tests only for a class of a test: they say nothing about the running system.
    fn files_beside(&self, (declaring, _): Class<'a>) -> impl Iterator<Item = &'a TypedFileRecord> {
        let is_test = |file: &TypedFileRecord| file.language.is_test_path(&file.file_path);
        let with_tests = is_test(declaring);
        let files = self.values.files.iter();
        files.filter(move |file| with_tests || !is_test(file))
    }

    /// The calls that make an object of `class`.
    fn makers(&self, class: Class<'a>) -> Vec<Maker<'a>> {
        let (_, name) = class;
        let calls = self.files_beside(class).flat_map(|file| {
            let is_alias = |called: &str| {
                let mut imports = file.imports.iter();
                imports.any(|i| i.codeword == called && i.orig_name == name)
            };
            let makes = move |call: &&ParsedCallStatement| {
                let call = &call.metadata;
                let called = call.function_name.as_str();
                if called == "cls" {
                    let around = call.enclosing_class_name.as_deref();
                    // Also a method that `class` inherits.
                    let mut lineage = self.values.names.lineage(class).into_iter();
                    return around.is_some_and(|c| lineage.any(|own| is_same(own, (file, c))));
                }
                let last = called.rsplit('.').next().unwrap_or(called);
                (last == name || is_alias(called))
                    && self
                        .values
                        .names
                        .class(file, called)
                        .is_some_and(|c| is_same(c, class))
            };
            let calls = file.call_statements.iter().filter(makes);
            calls.map(move |call| (file, call))
        });
        calls.collect()
    }

    /// The arguments of `call`, once per object that its function can run on. With the files that
    /// make that one, and the file of the call.
    fn arguments(
        &self,
        file: &'a TypedFileRecord,
        call: &ParsedCallStatement,
        depth: usize,
    ) -> Vec<(Vec<Expr>, Vec<Files>)> {
        let evaluate = self.values.evaluate;
        let mut callables = file.callables.iter();
        let module = callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME);
        let hash = call.metadata.enclosing_function_hash.as_deref();
        let hash = hash.or(module.map(|module| module.metadata.hash.as_str()));
        let function = hash.and_then(|hash| evaluate.function(file, hash));
        let Some(function) = function else {
            let names = evaluate.names_of(file);
            let arguments = self.values.arguments(file, arguments_of(call), &names);
            return vec![(arguments, vec![[file.file_path.clone()].into()])];
        };
        // Nobody has to make an object to run a static method or a class method.
        let method = method_around(file, &function.metadata.hash);
        let has_object = method.is_some_and(|method| {
            let first = method.metadata.parameters.first();
            first.is_some_and(|p| p.name == "self")
        });
        let objects = self
            .seen_by(file, &function.metadata.hash, depth)
            .into_iter();
        let arguments = objects.map(|(mut known, mut origins)| {
            if !has_object {
                origins = vec![Files::new()];
            }
            for files in &mut origins {
                files.insert(file.file_path.clone());
            }
            // Its callers can pass anything, not only the defaults.
            let parameters = function.metadata.parameters.iter().map(|p| &p.name);
            for name in parameters.chain(passed_from_outside(file, &function)) {
                let passed = || typed(Expr::Var(PASSED.to_string()));
                known.entry(name.clone()).or_insert_with(passed);
            }
            let names = evaluate.names_at(file, &function, Some(call.offset()), &known);
            let arguments = self.values.arguments(file, arguments_of(call), &names);
            (arguments, origins)
        });
        arguments.collect()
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
            let mut variables = self.values.class_body(class);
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

/// The function `hash`, or the outermost one around it.
fn method_around<'a>(file: &'a TypedFileRecord, hash: &str) -> Option<&'a ParsedCallable> {
    let mut callables = file.callables.iter();
    let function = callables.find(|c| c.metadata.hash == hash)?;
    // Equal texts can contain each other's hash only by a longer text.
    std::iter::successors(Some(function), |inner| {
        Some(function_around(file, inner)?.0)
    })
    .last()
}

/// The function around `inner`, and the variables that `inner` reads there.
fn function_around<'a>(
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
fn passed_from_outside<'a>(file: &'a TypedFileRecord, function: &ParsedCallable) -> &'a [String] {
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
