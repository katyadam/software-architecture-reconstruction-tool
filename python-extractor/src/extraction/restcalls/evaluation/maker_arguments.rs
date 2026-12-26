//! What code passes to the constructor of an object, also through the functions around that call:
//! `make(url)` with `def make(base): return Client(base)`.

use models::{
    ParsedCallStatement, ParsedCallable,
    ir::{
        ast::Expr,
        origins::{Files, add},
        project::TypedFileRecord,
    },
};
use statix::{objects::Env, or_value::PASSED, python::parser::parse_expression, symbolic::leaves};

use super::{
    helpers::simple_name,
    names::{Class, is_same},
    object_arguments::attributes_as,
    object_index::Maker,
    object_values::{INIT, MAX_CHAIN, typed},
    objects::{Finder, arguments_of, method_around, passed_from_outside},
    scope::Scope,
};

/// Values or objects, each with the files that give them.
pub(super) type Passed<T> = Vec<(T, Vec<Files>)>;

impl<'a> Finder<'a, '_> {
    /// The arguments of `call`, once per object that its function can run on and per known call of
    /// that function. With the files that make the object and pass the values, and the file of the
    /// call. `own`: the class that the call makes an object of, if it says only `cls`.
    pub fn arguments(
        &self,
        maker: Maker<'a>,
        own: Option<Class<'a>>,
        depth: usize,
    ) -> Passed<Vec<Expr>> {
        self.values_at(maker, &arguments_of(maker.1), own, depth)
    }

    /// The values that `exprs` have together at the call. See [`Finder::arguments`].
    fn values_at(
        &self,
        (file, call): Maker<'a>,
        exprs: &[Expr],
        own: Option<Class<'a>>,
        depth: usize,
    ) -> Passed<Vec<Expr>> {
        let evaluate = self.values.evaluate;
        let hash = call.metadata.enclosing_function_hash.as_deref();
        let scope = Scope::inside(file, hash.unwrap_or_default());
        let hash = scope.helper.map(|function| &function.metadata.hash);
        let function = hash.and_then(|hash| evaluate.function(file, hash));
        let Some(function) = function else {
            let names = evaluate.names_of(file);
            let arguments = (self.values).arguments(&scope, exprs.to_vec(), &names, MAX_CHAIN);
            return vec![(arguments, vec![[file.file_path.clone()].into()])];
        };
        let arguments = |known: &Env| {
            let names = evaluate.names_at(file, &function, Some(call.offset()), known);
            (self.values).arguments(&scope, exprs.to_vec(), &names, MAX_CHAIN)
        };
        let mut found = Vec::new();
        for (known, origins) in self.known_in(&scope, &function, depth) {
            let alone = arguments(&known);
            let passed = match alone.iter().any(is_open) {
                true => self.passed_to(&scope, own, depth),
                false => None,
            };
            let Some(passed) = passed else {
                add(&mut found, alone, origins);
                continue;
            };
            // One that runs the function on another object passes nothing to this one.
            let passed = passed.into_iter().filter(|((on, _), _)| can_be(&known, on));
            for ((_, parameters), callers) in passed {
                let mut known = known.clone();
                known.extend(parameters);
                add(&mut found, arguments(&known), joined(&origins, &callers));
            }
        }
        found
    }

    /// What `function`, that of `scope`, sees of each object that it can run on. Its callers can
    /// pass anything, not only the defaults.
    fn known_in(&self, scope: &Scope<'a>, function: &ParsedCallable, depth: usize) -> Passed<Env> {
        let (file, hash) = (scope.file, &function.metadata.hash);
        // Nobody has to make an object to run a static method or a class method.
        let has_object = method_around(file, hash).is_some_and(|method| {
            let first = method.metadata.parameters.first();
            first.is_some_and(|p| p.name == "self")
        });
        let mut objects = self.seen_by(file, hash, depth);
        for (known, origins) in &mut objects {
            if !has_object {
                *origins = vec![Files::new()];
            }
            for files in origins {
                files.insert(file.file_path.clone());
            }
            let parameters = function.metadata.parameters.iter().map(|p| &p.name);
            for name in parameters.chain(passed_from_outside(file, function)) {
                let passed = || typed(Expr::Var(PASSED.to_string()));
                known.entry(name.clone()).or_insert_with(passed);
            }
        }
        objects
    }

    /// The attributes of the object that a call runs the function of `scope` on, and the
    /// parameters, once per call of it. `None` if no call is known but its
    /// own. `wanted`: only those on this class.
    fn passed_to(
        &self,
        scope: &Scope<'a>,
        wanted: Option<Class<'a>>,
        depth: usize,
    ) -> Option<Passed<(Env, Env)>> {
        let depth = depth.checked_sub(1)?;
        let function = scope.helper?;
        let mut parameters = function.metadata.parameters.iter();
        // The object of a constructor has its arguments already.
        if simple_name(&function.metadata) == INIT
            || parameters.all(|p| matches!(&p.name[..], "self" | "cls"))
        {
            return None;
        }
        let mut found = Vec::new();
        let mut is_for_others = false;
        for (call, class) in self.objects.callers(scope) {
            // The class around can be a base of `own`.
            let own = wanted.filter(|_| matches!(receiver(call.1), Some("self" | "cls")));
            if !self.is_on(wanted, class, own.is_some()) {
                is_for_others = true;
                continue;
            }
            for (passed, origins) in self.passed_by(call, (scope.file, function), own, depth) {
                add(&mut found, passed, origins);
            }
        }
        if !found.is_empty() && self.objects.is_handed_on(function) {
            let parameters = self
                .values
                .parameters(scope.file, function, Some(&[]), MAX_CHAIN);
            let file = Files::from([scope.file.file_path.clone()]);
            add(&mut found, (Env::new(), parameters), vec![file]);
        }
        (is_for_others || !found.is_empty()).then_some(found)
    }

    /// What `call` passes to `function` of `file`. See [`Finder::passed_to`].
    fn passed_by(
        &self,
        call: Maker<'a>,
        (file, function): (&'a TypedFileRecord, &'a ParsedCallable),
        own: Option<Class<'a>>,
        depth: usize,
    ) -> Passed<(Env, Env)> {
        let first = function.metadata.parameters.first();
        let object = receiver(call.1).filter(|_| first.is_some_and(|p| p.name == "self"));
        let mut exprs = arguments_of(call.1);
        let count = exprs.len();
        exprs.extend(object.and_then(parse_expression));
        let is_own = is_inside(call.1, function);
        let mut found = self.values_at(call, &exprs, own, depth);
        // It passes on what it gets itself.
        found.retain(|(values, _)| !is_own || !values[..count].iter().any(is_open));
        let found = found.into_iter().map(|(mut args, origins)| {
            let on = args.split_off(count).pop();
            let on = on.map_or_else(Env::new, |on| attributes_as("self", on));
            let parameters = (self.values).parameters(file, function, Some(&args), MAX_CHAIN);
            ((on, parameters), origins)
        });
        found.collect()
    }

    /// Is a call on `class` one on `own`? `is_inherited`: it can be on a subclass of `class`.
    fn is_on(&self, own: Option<Class<'a>>, class: Option<Class<'a>>, is_inherited: bool) -> bool {
        let (Some(own), Some(class)) = (own, class) else {
            return true;
        };
        let bases = || self.values.names.lineage(own);
        is_same(own, class) || is_inherited && bases().iter().any(|base| is_same(*base, class))
    }
}

/// Can the object with the attributes in `known` be `other`?
fn can_be(known: &Env, other: &Env) -> bool {
    other.iter().all(|(name, (_, other))| {
        let own = known.get(name).map(|(_, own)| own);
        own.is_none_or(|own| {
            let others = leaves(other);
            is_open(own) || is_open(other) || leaves(own).iter().all(|value| others.contains(value))
        })
    })
}

/// The object that `call` runs a method of.
fn receiver(call: &ParsedCallStatement) -> Option<&str> {
    let (object, _) = call.metadata.function_name.rsplit_once('.')?;
    Some(object.trim_end())
}

fn is_inside(call: &ParsedCallStatement, function: &ParsedCallable) -> bool {
    call.metadata.enclosing_function_hash.as_ref() == Some(&function.metadata.hash)
}

/// Can `value` depend on what a caller passes?
pub(super) fn is_open(value: &Expr) -> bool {
    match value {
        Expr::Literal(text) => text.contains('{'),
        Expr::StructLiteral { fields, .. } => fields.iter().any(|(_, value)| is_open(value)),
        Expr::Joined { vals } => vals.iter().any(is_open),
        _ => true,
    }
}

/// Each of `files` with each of `others`: they give a value together.
fn joined(files: &[Files], others: &[Files]) -> Vec<Files> {
    let pairs = files.iter();
    pairs
        .flat_map(|files| others.iter().map(move |other| files | other))
        .collect()
}
