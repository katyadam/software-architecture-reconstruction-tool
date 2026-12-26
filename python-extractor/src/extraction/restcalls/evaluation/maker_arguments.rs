//! What code passes to the constructor of an object, also through the functions around that call:
//! `make(url)` with `def make(base): return Client(base)`.

use models::{
    ParsedCallStatement, ParsedCallable,
    ir::{
        ast::Expr,
        origins::{Files, add},
    },
};
use statix::{objects::Env, or_value::PASSED};

use super::{
    helpers::simple_name,
    names::{Class, is_same},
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
        (file, call): Maker<'a>,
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
            let arguments = (self.values).arguments(&scope, arguments_of(call), &names, MAX_CHAIN);
            return vec![(arguments, vec![[file.file_path.clone()].into()])];
        };
        let arguments = |known: &Env| {
            let names = evaluate.names_at(file, &function, Some(call.offset()), known);
            (self.values).arguments(&scope, arguments_of(call), &names, MAX_CHAIN)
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
            for (parameters, callers) in passed {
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

    /// The parameters of the function of `scope`, once per call of it. `None` if no call is known.
    /// `own`: only those on this class.
    fn passed_to(
        &self,
        scope: &Scope<'a>,
        own: Option<Class<'a>>,
        depth: usize,
    ) -> Option<Passed<Env>> {
        let depth = depth.checked_sub(1)?;
        let function = scope.helper?;
        let mut parameters = function.metadata.parameters.iter();
        // The object of a constructor has its arguments already.
        if simple_name(&function.metadata) == INIT
            || parameters.all(|p| matches!(&p.name[..], "self" | "cls"))
        {
            return None;
        }
        let callers = self.objects.callers(scope);
        let mut found = Vec::new();
        for (call, class) in &callers {
            if let (Some(own), Some(class)) = (own, class)
                && !is_same(own, *class)
            {
                continue;
            }
            let is_own = is_inside(call.1, function);
            for (args, origins) in self.arguments(*call, None, depth) {
                // It passes on what it gets itself.
                if is_own && args.iter().any(is_open) {
                    continue;
                }
                let args = Some(&args[..]);
                let parameters = (self.values).parameters(scope.file, function, args, MAX_CHAIN);
                add(&mut found, parameters, origins);
            }
        }
        (!callers.is_empty()).then_some(found)
    }
}

fn is_inside(call: &ParsedCallStatement, function: &ParsedCallable) -> bool {
    call.metadata.enclosing_function_hash.as_ref() == Some(&function.metadata.hash)
}

/// Can `value` depend on what a caller passes?
fn is_open(value: &Expr) -> bool {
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
