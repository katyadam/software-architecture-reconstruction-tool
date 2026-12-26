//! The attributes that the objects with a name have where code makes them.

use std::cell::LazyCell;

use models::{
    Import, ParsedCallable,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{
    bindings::bound_names,
    objects::Env,
    or_value::{OR_CALL, UNSET_CALL},
    symbolic::is_own_field,
};

use super::{
    helpers::{is_module, simple_name},
    makings::{Making, collect_bindings},
    module_variables::is_read,
    names::Class,
    object_arguments::attributes_as,
    object_values::{INIT, MAX_CHAIN, POST_INIT, Values, definitions, field},
};
use crate::extraction::module::MODULE_CALLABLE_NAME;

impl<'a> Values<'a, '_> {
    /// Gives `function` of `file` the attributes of the object of `making`, where it makes it.
    /// Returns them by `name.x`. `known`: what the function sees from before.
    pub fn make(
        &self,
        file: &'a TypedFileRecord,
        function: &mut ParsedCallable,
        making: &Making,
        known: &Env,
        left: usize,
    ) -> Env {
        let offset = making.at.saturating_sub(function.ast.start);
        let names = (self.evaluate).names_at(file, function, Some(offset), known);
        let object = self.object_in(file, &making.value, &names, left);
        let attributes = object.map_or_else(Env::new, |o| attributes_as(&making.name, o));
        insert_values(&mut function.ast.statements, making.at, &attributes);
        attributes
    }

    /// The attributes of the objects that `function` of `file` has in its variables.
    pub fn objects_in(
        &self,
        file: &'a TypedFileRecord,
        mut function: ParsedCallable,
        known: &Env,
    ) -> Env {
        let mut objects = Env::new();
        for making in self.names.makings(file, &function, known) {
            if !is_own_field(&making.name) {
                objects.extend(self.make(file, &mut function, &making, known, MAX_CHAIN));
            }
        }
        objects
    }

    /// The attributes of the objects that the module `file` can name, also imported ones.
    pub fn module_objects(&self, file: &'a TypedFileRecord) -> Env {
        self.evaluate.once((&file.file_path, "all"), &|| {
            let mut objects = self.imported_objects(file, &|_| true);
            if let Some(module) = module_of(file) {
                objects.retain(|name, _| !is_bound_in(module, name));
            }
            objects.extend(self.own_objects(file));
            objects
        })
    }

    /// Those that the module `file` makes itself, and its variables that are made of objects.
    fn own_objects(&self, file: &'a TypedFileRecord) -> Env {
        self.evaluate.once((&file.file_path, "own"), &|| {
            let Some(module) = module_of(file) else {
                return Env::new();
            };
            let makes = !self.names.makings(file, module, &Env::new()).is_empty();
            // Few modules hand on what they import, and it costs a look at the others.
            let is_used = |name: &str| makes || is_read(file, name);
            let mut known = self.imported_objects(file, &is_used);
            known.retain(|name, _| !is_bound_in(module, name));
            let module = (makes || !known.is_empty()).then_some(module);
            let module = module.and_then(|m| self.evaluate.function(file, &m.metadata.hash));
            let Some(module) = module else {
                return Env::new();
            };
            // A value that the user gives for an attribute counts for the variables too.
            let made = || self.objects_in(file, module.clone(), &known);
            let mut own = self.evaluate.once((&file.file_path, "made"), &made);
            known.extend(own.clone());
            own.extend(self.variables_of(file, &module, &known));
            // Other modules can bind the variable like an attribute.
            let own = own.into_iter();
            let mut own = own.map(|(name, value)| (field(&name), value)).collect();
            if self.setters(&own).next().is_some() {
                // One that imports it can pass it to a function of another one.
                let users = self
                    .files
                    .iter()
                    .filter(|user| self.targets(user).any(|target| std::ptr::eq(target, file)));
                let related: Vec<_> = users.chain([file]).map(|file| (file, "")).collect();
                self.forget_assigned(&mut own, &related);
            }
            let own = own.into_iter();
            own.filter_map(|(name, v)| Some((name.strip_prefix("self.")?.to_string(), v)))
                .collect()
        })
    }

    fn imported_objects(&self, file: &'a TypedFileRecord, is_used: &dyn Fn(&str) -> bool) -> Env {
        let mut objects = Env::new();
        for import in file.imports.iter().filter(|i| is_used(&i.codeword)) {
            // Functions can import others by the same name.
            let is_other = |i: &Import| {
                i.codeword == import.codeword
                    && (&i.orig_module, &i.orig_name) != (&import.orig_module, &import.orig_name)
            };
            if file.imports.iter().any(is_other) {
                continue;
            }
            let Some((module, import)) = self.names.imported(&import.codeword, file) else {
                continue;
            };
            let prefix = match is_module(module, import) {
                true => String::new(),
                false => format!("{}.", import.orig_name),
            };
            let is_same = LazyCell::new(|| self.is_same_for(module, file));
            for (name, value) in self.own_objects(module) {
                let is_variable = !name.contains('.');
                if is_variable && !*is_same {
                    continue;
                }
                if name == import.orig_name && !is_module(module, import) {
                    objects.insert(import.codeword.clone(), value);
                } else if let Some(rest) = name.strip_prefix(&prefix) {
                    objects.insert(format!("{}.{rest}", import.codeword), value);
                }
            }
        }
        objects
    }

    /// The objects of the module `file` that `function` sees by their names.
    pub fn objects_around(&self, file: &'a TypedFileRecord, function: &ParsedCallable) -> Env {
        let mut objects = self.module_objects(file);
        objects.retain(|name, _| !is_bound_in(function, name));
        objects
    }

    /// Drops what is known of an object in an attribute that the methods of `class` set to
    /// something else too: it is not known which one counts.
    pub fn forget_remade(&self, class: Class<'a>, attributes: &mut Env) {
        if attributes.keys().all(|name| own_name(name) == name) {
            return;
        }
        let lineage = self.names.lineage(class);
        let mut bound = Vec::new();
        for (_, method) in definitions(&lineage) {
            let mut set = Vec::new();
            collect_bindings(&method.ast.statements, 0, &mut set);
            let is_constructor = [INIT, POST_INIT].contains(&simple_name(&method.metadata));
            bound.extend(set.into_iter().map(|(name, ..)| (name, is_constructor)));
        }
        let is_in_body = |own: &str| {
            let mut classes = lineage.iter().map(|(f, c)| &f.declared_types.classes[*c]);
            let is_own = |(name, value): &(String, String)| field(name) == own && value != "None";
            classes.any(|class| class.variables.iter().any(is_own))
        };
        attributes.retain(|name, _| {
            let own = own_name(name);
            let mut set = bound.iter().filter(|(other, _)| *other == own);
            own == name
                || match (set.next(), set.next()) {
                    (None, _) => true,
                    (Some((_, is_constructor)), None) => *is_constructor || !is_in_body(own),
                    _ => false,
                }
        });
    }

    /// Drops the attributes that a file sets from outside, if it knows one of `related` or one of
    /// them knows it.
    pub fn forget_assigned(&self, attributes: &mut Env, related: &[Class<'a>]) {
        let is_related =
            |file: &TypedFileRecord| related.iter().any(|(other, _)| std::ptr::eq(file, *other));
        let mut setters: Vec<_> = self.setters(attributes).collect();
        setters.sort_by_key(|file| std::ptr::from_ref(*file));
        setters.dedup_by_key(|file| std::ptr::from_ref(*file));
        for file in setters {
            let is_known = |(other, _): &Class<'a>| {
                self.targets(other).any(|target| std::ptr::eq(target, file))
            };
            if is_related(file)
                || self.targets(file).any(is_related)
                || related.iter().any(is_known)
            {
                attributes.retain(|name, _| !sets(file, name));
            }
        }
    }

    /// The files that set an attribute from outside that is called like one of `attributes`.
    fn setters<'s>(
        &'s self,
        attributes: &'s Env,
    ) -> impl Iterator<Item = &'a TypedFileRecord> + 's {
        let names = attributes.keys().flat_map(|name| attributes_in(name));
        let setters = names.filter_map(|name| self.setters.get(name));
        setters.flatten().copied()
    }

    /// The files that `from` imports.
    pub fn targets<'s>(
        &'s self,
        from: &'a TypedFileRecord,
    ) -> impl Iterator<Item = &'a TypedFileRecord> + 's {
        let imports = from.imports.iter();
        imports.filter_map(|i| Some(self.names.imported(&i.codeword, from)?.0))
    }
}

/// Does `file` set the attribute `self.x`, or one of the object in it, from outside?
fn sets(file: &TypedFileRecord, attribute: &str) -> bool {
    let assigned = &file.declared_types.assigned;
    attributes_in(attribute).any(|part| assigned.contains(part))
}

/// `conf` and `base` of `self.conf.base`.
fn attributes_in(name: &str) -> impl Iterator<Item = &str> {
    name.split('.').skip(1)
}

fn module_of(file: &TypedFileRecord) -> Option<&ParsedCallable> {
    let mut callables = file.callables.iter();
    callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME)
}

/// `self.conf` of `self.conf.base`.
pub(super) fn own_name(name: &str) -> &str {
    let mut dots = name.match_indices('.');
    dots.nth(1).map_or(name, |(at, _)| &name[..at])
}

fn root(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// Does `function` have its own variable for the object of the attribute `name`?
pub(super) fn is_bound_in(function: &ParsedCallable, name: &str) -> bool {
    let root = root(name);
    let mut parameters = function.metadata.parameters.iter();
    parameters.any(|p| p.name == root) || bound_names(&function.ast.statements).contains(&root)
}

/// Does `function` replace the object of the attribute `name`, also if it has one?
pub(super) fn is_rebound(function: &ParsedCallable, name: &str) -> bool {
    replaces(&function.ast.statements, root(name))
}

fn replaces(stmts: &[Stmt], object: &str) -> bool {
    let is_first = |args: &[Expr]| matches!(args, [Expr::Var(name), ..] if name == object);
    // `object or ..`, `if object is None: ..`
    let asks = |expr: &Expr, call: &str| matches!(expr, Expr::Call { name, args, .. } if name == call && is_first(args));
    stmts.iter().any(|stmt| match stmt {
        Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value } => {
            name == object && !asks(value, OR_CALL)
        }
        Stmt::Unread(name) => name == object,
        Stmt::If {
            condition,
            then_branch,
            else_branch,
        } => {
            !asks(condition, UNSET_CALL) && replaces(then_branch, object)
                || replaces(else_branch.as_deref().unwrap_or_default(), object)
        }
        Stmt::TryCatch {
            try_branch,
            catch_branch,
        } => replaces(try_branch, object) || replaces(catch_branch, object),
        _ => false,
    })
}

/// Sets the attributes right before the innermost statement at byte `at`, if it is in `stmts`.
pub(super) fn insert_values(stmts: &mut Vec<Stmt>, at: u32, attributes: &Env) -> bool {
    let is_inside = stmts.iter_mut().any(|stmt| match stmt {
        Stmt::If {
            then_branch: first,
            else_branch: Some(second),
            ..
        }
        | Stmt::TryCatch {
            try_branch: first,
            catch_branch: second,
        } => insert_values(first, at, attributes) || insert_values(second, at, attributes),
        Stmt::If { then_branch, .. } => insert_values(then_branch, at, attributes),
        _ => false,
    });
    let is_there = |stmt: &Stmt| match stmt {
        Stmt::Site { span, .. } => (span.start_byte..span.end_byte).contains(&at),
        _ => false,
    };
    // The marker of a statement comes before those inside it.
    let (false, Some(marker)) = (is_inside, stmts.iter().rposition(is_there)) else {
        return is_inside;
    };
    let values = attributes
        .iter()
        .map(|(name, (_, value))| Stmt::Declaration {
            name: name.clone(),
            dtype: None,
            value: value.clone(),
        });
    let values: Vec<_> = values.collect();
    stmts.splice(marker + 1..marker + 1, values);
    true
}
