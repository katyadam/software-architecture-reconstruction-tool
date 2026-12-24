//! The objects that code makes and gives a name, and the attributes that they have there:
//! `conf = Conf(..)` and `self.conf = Conf(..)`.

use models::{
    Import, ParsedCallable,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{
    call_site::bound_names,
    expr::flatten_attr_to_dot_key,
    objects::Env,
    or_value::is_flag,
    symbolic::{is_none, is_own_field},
};

use super::{
    helpers::is_module,
    names::{Class, Names},
    object_values::{MAX_CHAIN, Values, definitions, field},
};
use crate::extraction::{entities::attributes::rebound, module::MODULE_CALLABLE_NAME};

/// `name = C(..)`.
pub(super) struct Making<'a> {
    name: String,
    class: Class<'a>,
    args: Vec<Expr>,
    /// A byte of the statement.
    pub at: u32,
}

impl<'a> Names<'a> {
    /// The objects that `function` of `file` gives a name that has no other value there but
    /// `None`.
    pub fn makings(&self, file: &'a TypedFileRecord, function: &ParsedCallable) -> Vec<Making<'a>> {
        let mut bound = Vec::new();
        collect_bindings(&function.ast.statements, 0, &mut bound);
        let is_only = |name: &str| {
            let mut parameters = function.metadata.parameters.iter();
            bound.iter().filter(|(other, ..)| *other == name).count() == 1
                && !parameters.any(|p| p.name == name)
                && !file.imports.iter().any(|import| import.codeword == name)
                && !file.declared_types.assigned.contains(&rebound(name))
        };
        let makings = bound.iter().filter_map(|(name, value, at)| {
            let Expr::Call {
                name: called,
                receiver,
                args,
            } = (*value)?
            else {
                return None;
            };
            let written = match receiver.as_deref() {
                None => called.clone(),
                Some(module) if is_dotted(module) => flatten_attr_to_dot_key(module, called),
                Some(_) => return None,
            };
            let class = self.class(file, &written)?;
            is_only(name).then(|| Making {
                name: name.to_string(),
                class,
                args: args.clone(),
                at: *at,
            })
        });
        makings.collect()
    }

    /// The class of the object in `attribute`, `self.x`, of an object of `class`, if no method
    /// gives it another value, also none of a subclass.
    pub fn class_in(
        &self,
        class: Class<'a>,
        attribute: &str,
        files: &'a [TypedFileRecord],
    ) -> Option<Class<'a>> {
        let lineage = [&self.lineage(class)[..], &self.subclasses(class, files)].concat();
        let mut bound = Vec::new();
        for (_, method) in definitions(&lineage) {
            collect_bindings(&method.ast.statements, 0, &mut bound);
        }
        if bound.iter().filter(|(name, ..)| *name == attribute).count() != 1 {
            return None;
        }
        let makings = definitions(&lineage).flat_map(|(file, m)| self.makings(file, m));
        let mut made = makings.filter(|making| making.name == attribute);
        made.next().map(|making| making.class)
    }
}

impl<'a> Values<'a, '_> {
    /// Gives `function` of `file` the attributes of the object of `making`, where it makes it.
    /// Returns them by `name.x`. `known`: what the function sees from before.
    pub fn make(
        &self,
        file: &'a TypedFileRecord,
        function: &mut ParsedCallable,
        making: &Making<'a>,
        known: &Env,
        left: usize,
    ) -> Env {
        let offset = making.at.saturating_sub(function.ast.start);
        let names = (self.evaluate).names_at(file, function, Some(offset), known);
        let args = self.arguments(file, making.args.clone(), &names);
        // Objects in objects: fewer each time, as one can make several.
        let mut attributes = self.object(making.class, Some(&args), left / 4).attributes;
        let mut related = self.names.lineage(making.class);
        related.push((file, ""));
        self.forget_assigned(&mut attributes, &related);
        // A flag is often only the default of a setting: it must not decide on a branch.
        attributes.retain(|_, (_, value)| !is_flag(value));
        let attributes = attributes.into_iter();
        let attributes = attributes
            .map(|(name, value)| (name.replacen("self", &making.name, 1), value))
            .collect();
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
        for making in self.names.makings(file, &function) {
            if !is_own_field(&making.name) {
                objects.extend(self.make(file, &mut function, &making, known, MAX_CHAIN));
            }
        }
        objects
    }

    /// The attributes of the objects that the module `file` can name, also imported ones.
    pub fn module_objects(&self, file: &'a TypedFileRecord) -> Env {
        self.evaluate.once((&file.file_path, "all"), &|| {
            let mut objects = self.imported_objects(file);
            if let Some(module) = module_of(file) {
                objects.retain(|name, _| !is_bound_in(module, name));
            }
            objects.extend(self.own_objects(file));
            objects
        })
    }

    /// Those that the module `file` makes itself.
    fn own_objects(&self, file: &'a TypedFileRecord) -> Env {
        self.evaluate.once((&file.file_path, "own"), &|| {
            let module = module_of(file).filter(|m| !self.names.makings(file, m).is_empty());
            let module = module.and_then(|m| self.evaluate.function(file, &m.metadata.hash));
            let Some(module) = module else {
                return Env::new();
            };
            let imported = self.imported_objects(file);
            // Other modules can bind the variable like an attribute.
            let own = self.objects_in(file, module, &imported).into_iter();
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

    fn imported_objects(&self, file: &'a TypedFileRecord) -> Env {
        let mut objects = Env::new();
        for import in &file.imports {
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
            for (name, value) in self.own_objects(module) {
                if let Some(rest) = name.strip_prefix(&prefix) {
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
        let mut bound = Vec::new();
        for (_, method) in definitions(&self.names.lineage(class)) {
            collect_bindings(&method.ast.statements, 0, &mut bound);
        }
        attributes.retain(|name, _| {
            let own = own_name(name);
            own == name || bound.iter().filter(|(other, ..)| *other == own).count() == 1
        });
    }

    /// Drops the attributes that a file sets from outside, if it knows one of `related` or one of
    /// them knows it.
    pub fn forget_assigned(&self, attributes: &mut Env, related: &[Class<'a>]) {
        let is_related =
            |file: &TypedFileRecord| related.iter().any(|(other, _)| std::ptr::eq(file, *other));
        let setters: Vec<_> = self.setters(attributes).collect();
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
        self.files.iter().filter(|file| {
            !file.language.is_test_path(&file.file_path)
                && attributes.keys().any(|name| sets(file, name))
        })
    }

    /// The files that `from` imports.
    fn targets<'s>(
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
    let mut parts = attribute.split('.').skip(1);
    !assigned.is_empty() && parts.any(|part| assigned.contains(part))
}

/// `a.b.c`.
fn is_dotted(expr: &Expr) -> bool {
    match expr {
        Expr::Attr { object, .. } => is_dotted(object),
        expr => matches!(expr, Expr::Var(_)),
    }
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

/// Each binding in `stmts` to something else than `None`: the name, the value if it is read, and
/// a byte of its statement. `at`: one of the statement around them.
fn collect_bindings<'s>(
    stmts: &'s [Stmt],
    mut at: u32,
    bound: &mut Vec<(&'s str, Option<&'s Expr>, u32)>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Site { span, .. } => at = span.start_byte,
            Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value }
                if !is_none(value) =>
            {
                bound.push((name, Some(value), at));
            }
            Stmt::Unread(name) => bound.push((name, None, at)),
            Stmt::If {
                then_branch: first,
                else_branch: second,
                ..
            } => {
                collect_bindings(first, at, bound);
                collect_bindings(second.as_deref().unwrap_or_default(), at, bound);
            }
            Stmt::TryCatch {
                try_branch: first,
                catch_branch: second,
            } => {
                collect_bindings(first, at, bound);
                collect_bindings(second, at, bound);
            }
            _ => {}
        }
    }
}
