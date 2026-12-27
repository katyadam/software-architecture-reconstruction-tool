//! What the body of the class, the constructor and the other methods give the attributes of an
//! object.

use std::collections::BTreeSet;

use models::{
    ParsedCallStatement, ParsedCallable,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{
    matcher::CallableMatcher,
    objects::{Env, Evaluate},
    or_value::PASSED,
    python::{matcher::PythonCallableMatcher, own_class::OWN_CLASS, parser::KEYWORD},
    symbolic::{is_own_field, leaves},
};

use super::{
    helpers::simple_name,
    made_objects::{insert_values, is_rebound, own_name},
    makings::Making,
    names::{Class, Method, Names},
    object_index::Setters,
    objects::{arguments_of, calls_in},
    overrides::{class_text, has_replaced},
    scope::Scope,
};

use crate::extraction::entities::attributes::ALL_ATTRIBUTES;

pub(super) const INIT: &str = "__init__";

/// What a generated constructor runs at its end.
pub(super) const POST_INIT: &str = "__post_init__";

/// Longest chain of constructors that call each other.
pub(super) const MAX_CHAIN: usize = 16;

/// An object, with an empty value for what is not known.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Made {
    /// `self.x` -> value.
    pub attributes: Env,
    /// The parameters of each constructor that ran, by its hash.
    pub arguments: Vec<(String, Env)>,
}

pub(super) struct Values<'a, 'e> {
    pub names: &'e Names<'a>,
    pub files: &'a [TypedFileRecord],
    /// See [`super::object_index::Objects`].
    pub setters: &'e Setters<'a>,
    pub evaluate: &'e dyn Evaluate,
}

/// What a constructor does to its object, in that order.
enum Step<'a> {
    Make(Making),
    /// It runs this constructor, if it is known, and whether on the object itself.
    Base(&'a ParsedCallStatement, Option<Method<'a>>, bool),
}

pub(super) fn field(name: &str) -> String {
    format!("self.{name}")
}

pub(super) fn typed(value: Expr) -> (Option<String>, Expr) {
    let is_text = matches!(value, Expr::Literal(_) | Expr::Joined { .. });
    (is_text.then(|| "String".to_string()), value)
}

impl<'a> Values<'a, '_> {
    /// The object that a call with `args` makes; with the defaults if there is no call. `left`:
    /// how many constructors can run inside each other.
    pub fn object(&self, class: Class<'a>, args: Option<&[Expr]>, left: usize) -> Made {
        if left == 0 {
            return Made::default();
        }
        let mut made = Made {
            attributes: self.class_body(class, left),
            arguments: vec![],
        };
        set_class(class, &mut made.attributes);
        match self.names.method_of(class, INIT) {
            Some(init) => {
                self.add_first_properties(class, &mut made.attributes, left);
                self.construct(init, args, &mut made, left);
            }
            None if args.is_some_and(|args| !args.is_empty()) => {
                self.construct_from_fields(class, args.unwrap_or_default(), &mut made.attributes);
            }
            None => self.forget_constructed(&self.names.lineage(class), &[], &mut made.attributes),
        }
        if let (None, Some(end)) = (
            self.names.method_of(class, INIT),
            self.names.method_of(class, POST_INIT),
        ) {
            self.add_first_properties(class, &mut made.attributes, left);
            self.construct(end, Some(&[]), &mut made, left);
        }
        self.set_by_methods(class, &mut made.attributes, left);
        self.forget_remade(class, &mut made.attributes);
        self.forget_unsure(class, &mut made.attributes);
        set_class(class, &mut made.attributes);
        self.add_properties(class, &mut made.attributes, left);
        made
    }

    /// Runs the constructor `init` with `args` on the object.
    fn construct(&self, init: Method<'a>, args: Option<&[Expr]>, made: &mut Made, left: usize) {
        let ((file, class), callable) = init;
        let hash = &callable.metadata.hash;
        let Some(mut function) = self.evaluate.function(file, hash) else {
            return;
        };
        let arguments = self.parameters(file, callable, args, left);
        // An object from before is another one.
        let set = fields_set(&function.ast.statements);
        let is_same = |name: &String| own_name(name) == name || !set.contains(own_name(name));
        made.attributes.retain(|name, _| is_same(name));
        made.arguments.push((hash.clone(), arguments.clone()));
        let mut known = self.objects_around(file, &function);
        known.extend(std::mem::take(&mut made.attributes));
        known.extend(arguments);
        // An object that the constructor replaces.
        known.retain(|name, _| !name.contains('.') || !is_rebound(&function, name));
        for (_, step) in self.steps((file, class), &function, &known) {
            let (call, next, is_bound) = match step {
                Step::Make(making) => {
                    self.make(file, &mut function, &making, &known, left);
                    continue;
                }
                Step::Base(call, next, is_bound) => (call, next, is_bound),
            };
            let offset = call.offset();
            let names = (self.evaluate).names_at(file, &function, Some(offset), &known);
            made.attributes = own_fields(&names);
            let scope = Scope::of_method((file, class), hash);
            let args = self.arguments(&scope, arguments_of(call), &names, left);
            // `Base.__init__(self, x)` passes the object itself.
            let args = &args[usize::from(!is_bound).min(args.len())..];
            match (next, left.checked_sub(1)) {
                (Some(next), Some(left)) => self.construct(next, Some(args), made, left),
                _ => {
                    let bases = &self.names.lineage((file, class))[1..];
                    self.forget_constructed(bases, args, &mut made.attributes);
                }
            }
            // An object that the base class replaces has other attributes.
            let is_lost = |name: &String| own_name(name) != name && is_own_field(name);
            let mut set: Env = (known.keys().filter(|name| is_lost(name)))
                .map(|name| (name.clone(), typed(Expr::Empty)))
                .collect();
            set.extend(made.attributes.clone());
            let at = function.ast.start + offset;
            insert_values(&mut function.ast.statements, at, &set);
        }
        made.attributes = own_fields(&self.evaluate.names_at(file, &function, None, &known));
    }

    /// The steps of the constructor `function` of `class`, with a byte of their statement.
    fn steps(
        &self,
        (file, class): Class<'a>,
        function: &ParsedCallable,
        known: &Env,
    ) -> Vec<(u32, Step<'a>)> {
        let made = self.names.makings(file, function, known).into_iter();
        let mut steps: Vec<_> = made.map(|m| (m.at, Step::Make(m))).collect();
        steps.extend(calls_in(file, &function.metadata.hash).filter_map(|call| {
            let (next, is_bound) = self.base_constructor((file, class), call)?;
            let at = function.ast.start + call.offset();
            Some((at, Step::Base(call, next, is_bound)))
        }));
        steps.sort_by_key(|(at, _)| *at);
        steps
    }

    /// After a constructor with `args` that is not known, or not which one of `classes`.
    fn forget_constructed(&self, classes: &[Class<'a>], args: &[Expr], attributes: &mut Env) {
        let keyword = |arg: &Expr| match arg {
            Expr::StructLiteral { type_name, fields } if type_name.as_deref() == Some(KEYWORD) => {
                let name = fields.first().map(|(name, _)| field(name));
                name.filter(|name| name != "self.")
            }
            _ => None,
        };
        let keywords: Option<BTreeSet<_>> = args.iter().map(keyword).collect();
        let constructors = definitions(classes).filter(|(_, m)| simple_name(&m.metadata) == INIT);
        let set: BTreeSet<_> = constructors
            .flat_map(|(_, init)| fields_set(&init.ast.statements))
            .collect();
        for (name, value) in attributes {
            let name = own_name(name);
            // An argument without a name can be for any attribute.
            if set.contains(name) || keywords.as_ref().is_none_or(|k| k.contains(name)) {
                *value = typed(Expr::Empty);
            }
        }
    }

    /// The constructor of a base class that `call` in a constructor of `class` runs, if it is
    /// known, and whether it is called on the object.
    fn base_constructor(
        &self,
        (file, class): Class<'a>,
        call: &ParsedCallStatement,
    ) -> Option<(Option<Method<'a>>, bool)> {
        let object = call.metadata.function_name.strip_suffix(INIT)?;
        let object = object.strip_suffix('.')?;
        if object.starts_with("super(") {
            return Some((self.names.super_method_of((file, class), INIT), true));
        }
        let base = self.names.class(file, object);
        Some((
            base.and_then(|base| self.names.method_of(base, INIT)),
            false,
        ))
    }

    /// Can `method`, which `class` inherits, run on an object of `class`?
    pub fn runs(&self, class: Class<'a>, method: &ParsedCallable) -> bool {
        let name = simple_name(&method.metadata);
        let Some(((file, _), own)) = self.names.method_of(class, name) else {
            return true;
        };
        let end = format!(".{name}");
        own.metadata.hash == method.metadata.hash
            || calls_in(file, &own.metadata.hash)
                .any(|call| call.metadata.function_name.ends_with(&end))
    }

    /// Adds the values that the other methods set: when they run is not known.
    fn set_by_methods(&self, class: Class<'a>, attributes: &mut Env, left: usize) {
        let lineage = self.names.lineage(class);
        let methods = definitions(&lineage)
            .filter(|(_, m)| ![INIT, POST_INIT].contains(&simple_name(&m.metadata)))
            .filter(|(_, m)| self.runs(class, m));
        let methods = methods.map(|(file, m)| (file, m, fields_set(&m.ast.statements)));
        let methods: Vec<_> = methods.filter(|(_, _, set)| !set.is_empty()).collect();
        let mut before = attributes.clone();
        self.forget_unsure(class, &mut before);
        for (index, (file, method, _)) in methods.iter().enumerate() {
            let Some(mut function) = self.evaluate.function(file, &method.metadata.hash) else {
                continue;
            };
            let others = methods.iter().enumerate().filter(|(i, _)| *i != index);
            let set_by_others = others.flat_map(|(_, (_, _, set))| set);
            let parameters = function.metadata.parameters.iter().map(|p| &p.name);
            let mut known = self.objects_around(file, &function);
            known.extend(before.clone());
            let unknown = |name: &String| (name.clone(), typed(Expr::Var(PASSED.to_string())));
            known.extend(set_by_others.chain(parameters).map(unknown));
            for making in self.names.makings(file, &function, &known) {
                self.make(file, &mut function, &making, &known, left);
            }
            let after = own_fields(&self.evaluate.names_at(file, &function, None, &known));
            for name in &fields_set(&function.ast.statements) {
                let (_, mut value) = after.get(name).cloned().unwrap_or_default();
                if let Some((_, old)) = attributes.remove(name) {
                    value = either(old, value);
                }
                attributes.insert(name.clone(), typed(value));
            }
        }
    }

    /// Drops the attributes that `class` sets in a way that is not read, and its properties.
    pub fn forget_unsure(&self, class: Class<'a>, attributes: &mut Env) {
        let mut replaced = BTreeSet::new();
        for (file, class) in self.names.lineage(class) {
            let declared = &file.declared_types.classes[class];
            if declared.unread.contains(ALL_ATTRIBUTES) {
                attributes.clear();
            }
            let methods = declared.methods.iter();
            // A variable has no hash, and hides the method of a base class.
            let (methods, variables): (Vec<_>, Vec<_>) =
                methods.partition(|(_, hashes)| hashes.iter().any(|h| !h.is_empty()));
            let methods = methods.into_iter().map(|(name, _)| name);
            let methods = methods.filter(|name| !replaced.contains(name));
            let unsure = declared.unread.iter().chain(methods);
            let unsure: BTreeSet<_> = unsure.map(|name| field(name)).collect();
            attributes.retain(|name, _| !unsure.contains(own_name(name)));
            replaced.extend(variables.into_iter().map(|(name, _)| name));
        }
    }
}

/// Notes the class of an object of `class` where its methods depend on it.
fn set_class(class: Class<'_>, attributes: &mut Env) {
    if has_replaced(class) {
        attributes.insert(OWN_CLASS.to_string(), typed(class_text(class)));
    }
}

/// Each method that `classes` declare, also those that others override.
pub(super) fn definitions<'a>(
    classes: &[Class<'a>],
) -> impl Iterator<Item = (&'a TypedFileRecord, &'a ParsedCallable)> {
    classes.iter().flat_map(|(file, class)| {
        let hashes = file.declared_types.classes[*class]
            .methods
            .values()
            .flatten();
        hashes.filter_map(|hash| {
            let mut callables = file.callables.iter();
            Some((*file, callables.find(|c| c.metadata.hash == *hash)?))
        })
    })
}

/// One of both values.
pub(super) fn either(left: Expr, right: Expr) -> Expr {
    let both = Expr::Joined {
        vals: vec![left, right],
    };
    match leaves(&both)[..] {
        [value] => value.clone(),
        _ => both,
    }
}

/// The attributes that `stmts` set.
pub(super) fn fields_set(stmts: &[Stmt]) -> BTreeSet<String> {
    let bound = statix::bindings::bound_names(stmts).into_iter();
    bound
        .filter(|name| is_own_field(name))
        .map(str::to_string)
        .collect()
}

/// The attributes among `names`.
fn own_fields(names: &Env) -> Env {
    let own = names.iter().filter(|(name, _)| is_own_field(name));
    own.map(|(name, (_, value))| (name.clone(), typed(closed(value.clone()))))
        .collect()
}

/// `value` for another function: a name in a hole would be one of that function.
pub(super) fn closed(value: Expr) -> Expr {
    let is_name = |hole: &str| {
        hole.chars()
            .all(|c| c.is_alphanumeric() || "_.".contains(c))
    };
    let rename = |hole: &str| is_name(hole).then(|| format!("{{{INIT}().{hole}}}"));
    match value {
        Expr::Literal(text) => {
            Expr::Literal(PythonCallableMatcher::new().fill_holes(&text, &rename))
        }
        Expr::Joined { vals } => Expr::Joined {
            vals: vals.into_iter().map(closed).collect(),
        },
        // Any other is no text.
        _ => Expr::Empty,
    }
}
