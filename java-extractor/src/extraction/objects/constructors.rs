//! What the constructors of a class and those that they call do to the fields.

use std::collections::{BTreeMap, BTreeSet};

use models::{
    ParsedCallStatement, ParsedCallable, Scope,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
    placeholders::names_secret,
};
use statix::{objects::Env, strings::is_number};

use super::{
    Class, Finder, Names,
    arguments::{Arguments, by_name, env_of, initializer, text_of},
};
use crate::extraction::calls::targets::{class_of, fits, last_part, paths_of};

/// Longest chain of constructors that call each other.
const MAX_CHAIN: usize = 16;

/// An object with what is known of it.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Made {
    /// By file and path of the class that declares the field.
    fields: BTreeMap<(String, String), Names>,
    /// The parameters of each constructor that ran, by its hash.
    pub parameters: BTreeMap<String, Names>,
}

enum Constructor<'a> {
    Declared(&'a ParsedCallable),
    /// Sets these fields.
    Generated(&'a [String]),
    Unsure,
}

impl<'a> Finder<'a, '_> {
    /// The object of `class` that a call with `arguments` makes, or a framework if there is none.
    pub fn construct(&self, class: Class<'a>, arguments: Option<&Arguments>) -> Made {
        let mut made = Made::default();
        self.run(class, arguments, &mut made, MAX_CHAIN);
        if arguments.is_none() {
            self.inject_fields(class, &mut made);
        }
        made
    }

    fn run(&self, class: Class<'a>, arguments: Option<&Arguments>, made: &mut Made, left: usize) {
        let Some(left) = left.checked_sub(1) else {
            return;
        };
        match constructor_of(class, arguments) {
            Constructor::Unsure => {}
            Constructor::Generated(fields) => {
                self.run_parents(class, made, left);
                if arguments.is_some() {
                    self.set_declared(class, made);
                }
                let texts = arguments.map_or(&[][..], |a| &a.texts).iter();
                let set = fields.iter().zip(texts);
                self.set_fields(class, set.map(|(f, t)| (f.clone(), t.clone())), made);
            }
            Constructor::Declared(constructor) => {
                self.run_declared(class, constructor, arguments, made, left);
            }
        }
    }

    fn run_parents(&self, class: Class<'a>, made: &mut Made, left: usize) {
        let is_interface =
            |(file, path): &Class| file.declared_types.mapped_interfaces.contains_key(*path);
        // An interface has no constructor, and there can be many ways up through others.
        for parent in self.objects.parents(class) {
            if !is_interface(&parent) {
                self.run(parent, Some(&Arguments::default()), made, left);
            }
        }
    }

    fn run_declared(
        &self,
        class: Class<'a>,
        constructor: &'a ParsedCallable,
        arguments: Option<&Arguments>,
        made: &mut Made,
        left: usize,
    ) {
        let (file, hash) = (class.0, &constructor.metadata.hash);
        let Some(function) = self.evaluate.function(file, hash) else {
            return;
        };
        let function = without_settings(function);
        let parameters = constructor.metadata.parameters.iter();
        let wanted = parameters.filter_map(|p| Some((p.name.as_str(), p.datatype.as_deref()?)));
        let passed = arguments.map(|a| by_name(&constructor.metadata, a));
        let passed = passed.unwrap_or_else(|| self.injected(class, hash, wanted));
        made.parameters.insert(hash.clone(), passed.clone());
        self.run_other(class, constructor, &passed, made, left);
        let before = self.fields_seen(class, made, false);
        let bound = file.declared_types.bound.get(hash);
        let is_bound = |name: &str| bound.is_some_and(|names| names.contains(name));
        let mut known = Env::new();
        let own = fields_of(class).map(|field| (field.to_string(), (None, Expr::Empty)));
        for (field, value) in own.chain(env_of(&before)) {
            known.insert(format!("this.{field}"), value.clone());
            if !is_bound(&field) {
                known.insert(field, value);
            }
        }
        let unknown = constructor.metadata.parameters.iter();
        known.extend(unknown.map(|p| (p.name.clone(), (None, Expr::Empty))));
        known.extend(env_of(&passed));
        let after = self.evaluate.names_at(file, &function, None, &known);
        let set = fields_of(class).map(|field| {
            let written = [format!("this.{field}"), field.to_string()];
            let mut written = written.iter().filter(|name| !is_bound(name));
            let changed = written.find(|name| after.get(*name) != known.get(*name));
            let value = match changed {
                Some(name) => after.get(name).and_then(|(_, value)| text_of(value)),
                None => before.get(field).cloned(),
            };
            // Numbers are added.
            let value = value.filter(|v| !is_number(v) || passed.values().any(|p| p == v));
            (field.to_string(), value)
        });
        self.set_fields(class, set, made);
    }

    /// The constructor that `constructor` starts with: `this(..)`, `super(..)`, or none written.
    fn run_other(
        &self,
        class: Class<'a>,
        constructor: &'a ParsedCallable,
        passed: &Names,
        made: &mut Made,
        left: usize,
    ) {
        let file = class.0;
        match other_constructor(file, &constructor.metadata.hash) {
            None => {
                self.run_parents(class, made, left);
                self.set_declared(class, made);
            }
            Some(call) => {
                let arguments = self.texts((file, call), Some(constructor), passed);
                if call.metadata.function_name.starts_with("this") {
                    return self.run(class, Some(&arguments), made, left);
                }
                for parent in self.objects.parents(class) {
                    self.run(parent, Some(&arguments), made, left);
                }
                self.set_declared(class, made);
            }
        }
    }

    /// Gives the fields of `class` the values that they are declared with.
    fn set_declared(&self, class: Class<'a>, made: &mut Made) {
        let declared = class.0.declared_types.constants.get(class.1);
        let around = initializer(last_part(class.1));
        let set = fields_of(class).map(|field| {
            let source = declared.and_then(|values| values.get(field));
            let text = source.and_then(|s| self.text(s, class.0, &around, &Env::new()));
            (field.to_string(), text.filter(|text| !is_number(text)))
        });
        self.set_fields(class, set, made);
    }

    /// Gives the clients of the framework to the fields that ask for one, with an annotation or in a
    /// generated constructor, and that no code of the file sets.
    fn inject_fields(&self, (file, path): Class<'a>, made: &mut Made) {
        let (types, assignments) = (&file.declared_types, &file.assignments);
        let set = (assignments.keys()).filter(|key| matches!(key.scope, Scope::Function(_)));
        let is_set = |name| set.clone().any(|k| last_part(&k.variable_name) == name);
        let annotated = types.qualifiers.get(path);
        let generated = types.generated_constructors.get(path).into_iter();
        let generated = generated.filter(|_| types.managed.contains(path)).flatten();
        let own = Scope::Class(last_part(path).to_string());
        let fields = assignments.iter().filter(|(key, field)| {
            let name = &key.variable_name;
            let is_asked = annotated.is_some_and(|fields| fields.contains_key(name))
                || generated.clone().flatten().any(|field| field == name);
            key.scope == own && field.value.is_empty() && is_asked && !is_set(name)
        });
        let wanted = fields.map(|(key, f)| (key.variable_name.as_str(), f.variable_type.as_str()));
        let found = self.injected((file, path), path, wanted);
        let key = (file.file_path.clone(), path.to_string());
        made.fields.entry(key).or_default().extend(found);
    }

    fn set_fields(
        &self,
        class: Class<'a>,
        fields: impl Iterator<Item = (String, Option<String>)>,
        made: &mut Made,
    ) {
        let key = (class.0.file_path.clone(), class.1.to_string());
        let own = made.fields.entry(key).or_default();
        for (field, text) in fields {
            let is_sure = !names_secret(&field) && !self.objects.is_reset(class, &field);
            match text.filter(|_| is_sure) {
                Some(text) => own.insert(field, text),
                None => own.remove(&field),
            };
        }
    }

    /// The known fields of the object `made` that code in `class` can name. `hidden`: also those
    /// that only the classes above it can.
    pub fn fields_seen(&self, class: Class<'a>, made: &Made, hidden: bool) -> Names {
        let mut seen = Names::new();
        let mut hiding = BTreeSet::new();
        let mut above = vec![class];
        let mut left = MAX_CHAIN;
        while let (Some((file, path)), Some(next)) = (above.pop(), left.checked_sub(1)) {
            left = next;
            let private = &file.declared_types.uninherited;
            let is_seen = |field: &str| {
                path == class.1 || hidden || private.get(&format!("{path}.{field}")) != Some(&true)
            };
            let key = (file.file_path.clone(), path.to_string());
            for (field, text) in made.fields.get(&key).into_iter().flatten() {
                if is_seen(field) && !hiding.contains(field.as_str()) {
                    seen.entry(field.clone()).or_insert_with(|| text.clone());
                }
            }
            // Also one without a known value hides that of a class above.
            hiding.extend(fields_of((file, path)));
            let constants = file.declared_types.constants.get(path).into_iter();
            hiding.extend(constants.flatten().map(|(field, _)| field.as_str()));
            above.extend(self.objects.parents((file, path)));
        }
        seen
    }
}

/// The constructor of `class` that runs with `arguments`, or that a framework calls.
fn constructor_of<'a>((file, path): Class<'a>, arguments: Option<&Arguments>) -> Constructor<'a> {
    let is_own = |c: &&ParsedCallable| {
        c.metadata.is_constructor
            && class_of(&c.metadata) == last_part(path)
            && paths_of(&c.metadata, file).count() == 1
    };
    let declared: Vec<_> = file.callables.iter().filter(is_own).collect();
    let generated = file.declared_types.generated_constructors.get(path);
    let Some(arguments) = arguments else {
        return match declared[..] {
            [] => Constructor::Generated(&[]),
            [only] => Constructor::Declared(only),
            _ => Constructor::Unsure,
        };
    };
    let types: Vec<_> = arguments.types.iter().map(Option::as_deref).collect();
    let is_called = |c: &&&ParsedCallable| fits(&c.metadata.parameters, &types);
    let mut called = declared.iter().filter(is_called);
    match (called.next(), called.next()) {
        (Some(only), None) => return Constructor::Declared(only),
        (Some(_), Some(_)) => return Constructor::Unsure,
        _ => {}
    }
    let mut generated = generated.into_iter().flatten();
    match generated.find(|fields| fields.len() == types.len()) {
        Some(fields) => Constructor::Generated(fields),
        None if declared.is_empty() && types.is_empty() => Constructor::Generated(&[]),
        None => Constructor::Unsure,
    }
}

/// `this(..)` or `super(..)` in the constructor `hash`.
fn other_constructor<'a>(file: &'a TypedFileRecord, hash: &str) -> Option<&'a ParsedCallStatement> {
    let mut calls = file.call_statements.iter();
    calls.find(|call| {
        let called = &call.metadata.function_name;
        call.metadata.enclosing_function_hash.as_deref() == Some(hash)
            && (called.starts_with("this(") || called.starts_with("super("))
    })
}

/// The fields of `class` that do not have the value of their declaration.
fn fields_of<'a>((file, path): Class<'a>) -> impl Iterator<Item = &'a str> {
    let fields = file.declared_types.assigned.iter();
    fields.filter_map(move |field| {
        let name = field.strip_prefix(path)?.strip_prefix('.')?;
        (!name.contains('.')).then_some(name)
    })
}

/// `constructor` without the values of settings, which stand before its first statement: an
/// argument counts instead.
fn without_settings(mut constructor: ParsedCallable) -> ParsedCallable {
    let parameters = &constructor.metadata.parameters;
    let statements = &mut constructor.ast.statements;
    let is_marker = |stmt: &Stmt| matches!(stmt, Stmt::Site { .. });
    let mut before = statements.iter().position(is_marker).unwrap_or(0);
    statements.retain(|stmt| {
        let is_before = before > 0;
        before = before.saturating_sub(1);
        !is_before
            || !matches!(stmt, Stmt::Declaration { name, .. } if parameters.iter().any(|p| p.name == *name))
    });
    constructor
}
