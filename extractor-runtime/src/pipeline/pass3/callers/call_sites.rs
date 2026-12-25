//! Which calls run a function of the project.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use models::{
    Assignment, AssignmentKey, CallStatement, Callable, Namespace, ParsedCallable, Scope,
    ir::{
        ast::Stmt,
        language::Language,
        language_rules::{CallIn, FindCalls, FindMethods},
        project::{ImportKind, ProjectIR, TypedFileRecord},
    },
};

use statix::bindings::{count_bindings, count_values};

use crate::{
    language_rules::rules,
    pipeline::pass3::{
        environment::pass_module::MODULE_CALLABLE_NAME,
        values::definitions::{MAX_STEPS, declaration, declares},
    },
};

/// See [`Callers::calls_of`].
pub(crate) type CallsOf<'a> = dyn Fn(&Callable, Language) -> Vec<CallIn<'a>> + 'a;

/// The calls of the project, looked up by what they run.
pub(crate) struct Callers<'p> {
    project_ir: &'p ProjectIR,
    by_language: RefCell<HashMap<Language, Rc<dyn FindCalls<'p> + 'p>>>,
}

impl<'p> Callers<'p> {
    pub fn new(project_ir: &'p ProjectIR) -> Self {
        Self {
            project_ir,
            by_language: RefCell::default(),
        }
    }

    /// The calls that run `callee`, each with its file. Those of tests say nothing about the
    /// running system.
    pub fn calls_of(&self, callee: &Callable, language: Language) -> Vec<CallIn<'p>> {
        let mut by_language = self.by_language.borrow_mut();
        let finder = by_language.entry(language).or_insert_with(|| {
            let own = rules(language).callers(&self.project_ir.files);
            own.map_or_else(
                || Rc::new(ByName::new(language, self.project_ir)) as _,
                Rc::from,
            )
        });
        let is_test = |path: &str| language.is_test_path(path);
        let mut calls = finder.calls_of(callee);
        calls.retain(|(file, _)| is_test(&callee.file_path) || !is_test(&file.file_path));
        calls
    }
}

/// Names and imports tell what a call runs.
struct ByName<'p> {
    language: Language,
    project_ir: &'p ProjectIR,
    methods: Option<Box<dyn FindMethods<'p> + 'p>>,
    /// What each call on an object runs, by the address of the call.
    run: RefCell<HashMap<*const CallStatement, Option<&'p ParsedCallable>>>,
    /// By the name that the function or class has where it is declared.
    calls: HashMap<&'p str, Vec<CallIn<'p>>>,
}

impl<'p> ByName<'p> {
    fn new(language: Language, project_ir: &'p ProjectIR) -> Self {
        let mut calls: HashMap<&str, Vec<CallIn>> = HashMap::new();
        for file in project_ir.files.iter().filter(|f| f.language == language) {
            for call in &file.call_statements {
                let written = call.metadata.function_name.as_str();
                let name = match written.rsplit_once('.') {
                    Some((_, name)) => name,
                    None => {
                        let mut imports = file.imports.iter();
                        let import = imports.find(|i| i.codeword == written);
                        import.map_or(written, |i| &i.orig_name)
                    }
                };
                calls.entry(name).or_default().push((file, call));
            }
        }
        Self {
            language,
            project_ir,
            methods: rules(language).methods(&project_ir.files),
            run: RefCell::default(),
            calls,
        }
    }
}

impl<'p> FindCalls<'p> for ByName<'p> {
    fn calls_of(&self, callee: &Callable) -> Vec<CallIn<'p>> {
        let mut names = vec![rules(self.language).simple_name(&callee.name)];
        if let (Namespace::Class(class), true) = (&callee.namespace, callee.is_constructor) {
            names.push(class);
        }
        let calls = names.iter().filter_map(|name| self.calls.get(name));
        calls
            .flatten()
            .copied()
            .filter(|(file, call)| {
                let call = &call.metadata;
                runs(call, callee, file, self.project_ir)
                    || self.runs_in_module(call, callee, file)
                    || self.runs_method(call, callee, file)
            })
            .collect()
    }
}

impl<'p> ByName<'p> {
    /// Does `call` run `callee` as a function of a module, `module.function(..)`?
    fn runs_in_module(
        &self,
        call: &CallStatement,
        callee: &Callable,
        file: &TypedFileRecord,
    ) -> bool {
        let object = call.function_name.rsplit_once('.');
        let (Namespace::Module(_), Some((module, called))) = (&callee.namespace, object) else {
            return false;
        };
        let name = rules(self.language).simple_name(&callee.name);
        match self.module_of(module, call, file) {
            Some(module) if module.file_path == callee.file_path => called == name,
            Some(module) => {
                let mut own = module.callables.iter().map(|c| &c.metadata);
                let is_own = own.any(|c| {
                    matches!(c.namespace, Namespace::Module(_))
                        && rules(self.language).simple_name(&c.name) == called
                });
                !is_own && is_named(called, name, callee, module, self.project_ir)
            }
            // The import graph also knows modules by the end of their path.
            None => {
                let kind = imported_from(callee, module, file, self.project_ir);
                called == name
                    && matches!(kind, Some(ImportKind::Module))
                    && !is_rebound(module, call, file)
            }
        }
    }

    /// The module that `name` stands for at `call`.
    fn module_of(
        &self,
        name: &str,
        call: &CallStatement,
        file: &TypedFileRecord,
    ) -> Option<&'p TypedFileRecord> {
        let module = self.methods.as_ref()?.module_of(name, file)?;
        (!is_rebound(name, call, file)).then_some(module)
    }

    /// The class of `module.object`, and the file that names it.
    fn class_in_module(
        &self,
        object: &str,
        call: &CallStatement,
        file: &TypedFileRecord,
    ) -> Option<(&'p str, &'p TypedFileRecord)> {
        let (module, object) = object.rsplit_once('.')?;
        let module = self.module_of(module, call, file)?;
        if !declares(object, module) {
            return None;
        }
        made_class(declaration(object, module, self.project_ir, MAX_STEPS)?)
    }

    /// Does `call` run `callee` as a method that its object inherits, on an object in an
    /// attribute, or on a class?
    fn runs_method(
        &self,
        call: &'p CallStatement,
        callee: &Callable,
        file: &'p TypedFileRecord,
    ) -> bool {
        let object = call.function_name.rsplit_once('.');
        let (Some(methods), Some((object, name))) = (&self.methods, object) else {
            return false;
        };
        if !matches!(callee.namespace, Namespace::Class(_)) {
            return false;
        }
        let mut run = self.run.borrow_mut();
        let method = run.entry(call).or_insert_with(|| {
            let method = methods.method_on_self(object, name, (file, call));
            // `Orders.publish(..)`. Not on a subclass or by another name: whether the object is an
            // argument is told by the name of the class.
            let on_class = || {
                let root = object.split('.').next().unwrap_or(object);
                let is_free = bindings_at(root, call, file) == 0;
                let method = is_free.then(|| methods.method_of((object, file), name))??;
                let class = object.rsplit('.').next().unwrap_or(object);
                let own = &method.metadata.namespace;
                matches!(own, Namespace::Class(own) if own == class).then_some(method)
            };
            method.or_else(on_class).or_else(|| {
                let class = class_of(object, call, file, self.project_ir)
                    .or_else(|| self.class_in_module(object, call, file))?;
                methods.method_of(class, name)
            })
        });
        method.is_some_and(|method| method.metadata == *callee)
    }
}

fn runs(
    call: &CallStatement,
    callee: &Callable,
    file: &TypedFileRecord,
    project_ir: &ProjectIR,
) -> bool {
    let name = rules(file.language).simple_name(&callee.name);
    let (receiver, called) = match call.function_name.rsplit_once('.') {
        Some((receiver, called)) => (Some(receiver), called),
        None => (None, call.function_name.as_str()),
    };
    let is = |symbol: &str, declared: &str, file: &TypedFileRecord| {
        is_named(symbol, declared, callee, file, project_ir)
    };
    match (&callee.namespace, receiver) {
        (Namespace::Module(_), None) => {
            is(called, name, file) && is_unshadowed(called, callee, call, file)
        }
        (Namespace::Class(class), None) => callee.is_constructor && is(called, class, file),
        (Namespace::Class(class), Some(receiver)) if called == name => {
            let first = callee.parameters.first();
            let own = call.is_self_invoke
                && first.is_some_and(|p| p.name == receiver)
                && file.file_path == callee.file_path
                && call.enclosing_class_name.as_ref() == Some(class);
            let object = || class_of(receiver, call, file, project_ir);
            own || object().is_some_and(|(symbol, file)| is(symbol, class, file))
        }
        _ => false,
    }
}

/// Whether `file` calls `declared`, a name in the file of `callee`, `symbol`.
fn is_named(
    symbol: &str,
    declared: &str,
    callee: &Callable,
    file: &TypedFileRecord,
    project_ir: &ProjectIR,
) -> bool {
    match file.imports.iter().find(|i| i.codeword == symbol) {
        Some(import) => {
            import.orig_name == declared
                && imported_from(callee, symbol, file, project_ir).is_some()
        }
        None => file.file_path == callee.file_path && declared == symbol,
    }
}

/// Whether the imported `name` can be something else at `call`. `None` stands for an import that
/// failed.
fn is_rebound(name: &str, call: &CallStatement, file: &TypedFileRecord) -> bool {
    let root = name.split('.').next().unwrap_or(name);
    let hash = call.enclosing_function_hash.as_deref().unwrap_or_default();
    let mut callables = file.callables.iter();
    let module = callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME);
    bindings_in(root, hash, file, count_values) > 0
        || module.is_some_and(|module| count_values(&module.ast.statements, root) > 0)
}

/// What `symbol` in `file` is, if it is imported from the file of `callee`.
fn imported_from<'p>(
    callee: &Callable,
    symbol: &str,
    file: &TypedFileRecord,
    project_ir: &'p ProjectIR,
) -> Option<&'p ImportKind> {
    // Functions of a file can import the same name from different modules.
    let mut imports = file.imports.iter().filter(|i| i.codeword == symbol);
    let first = imports.next()?;
    if imports.any(|i| i.orig_module != first.orig_module) {
        return None;
    }
    let target = project_ir.import_graph.lookup(&file.file_path, symbol)?;
    (target.source_file == callee.file_path).then_some(&target.kind)
}

/// Whether no function around `call` binds the name `called` to something else than `callee`.
fn is_unshadowed(
    called: &str,
    callee: &Callable,
    call: &CallStatement,
    file: &TypedFileRecord,
) -> bool {
    let definers = file.callables.iter().filter(|c| defines(c, &callee.hash));
    let definers: Vec<_> = definers.map(|c| &c.metadata.hash).collect();
    // The definition of a nested function is a binding itself.
    let around = call.enclosing_function_hash.as_ref();
    let in_reach = definers.is_empty() || around.is_some_and(|hash| definers.contains(&hash));
    in_reach && bindings_at(called, call, file) == usize::from(!definers.is_empty())
}

fn defines(function: &ParsedCallable, nested_hash: &str) -> bool {
    function.ast.nested.iter().any(|n| n.hash == nested_hash)
}

/// How often the function around `call`, and the functions around that, bind `name`.
pub(crate) fn bindings_at(name: &str, call: &CallStatement, file: &TypedFileRecord) -> usize {
    let hash = call.enclosing_function_hash.as_deref().unwrap_or_default();
    bindings_in(name, hash, file, count_bindings)
}

/// `count`: how often statements bind a name.
fn bindings_in(
    name: &str,
    function_hash: &str,
    file: &TypedFileRecord,
    count: fn(&[Stmt], &str) -> usize,
) -> usize {
    let has_name = |c: &&ParsedCallable| rules(file.language).simple_name(&c.metadata.name) == name;
    let mut functions = file.callables.iter();
    let Some(function) = functions.find(|c| c.metadata.hash == function_hash) else {
        return 0;
    };
    let parameters = function.metadata.parameters.iter();
    let nested = file.callables.iter().filter(has_name);
    let nested = nested.filter(|c| defines(function, &c.metadata.hash));
    let around = file.callables.iter().filter(|c| defines(c, function_hash));
    parameters.filter(|p| p.name == name).count()
        + count(&function.ast.statements, name)
        + nested.count()
        + around
            .map(|c| bindings_in(name, &c.metadata.hash, file, count))
            .sum::<usize>()
}

/// The declared class of `object`, or the one in `object = Class(..)`, and the file that names it.
/// `None` if `object` can be something else at `call`.
fn class_of<'a>(
    object: &str,
    call: &'a CallStatement,
    file: &'a TypedFileRecord,
    project_ir: &'a ProjectIR,
) -> Option<(&'a str, &'a TypedFileRecord)> {
    // Assignments know their function by its header only.
    let mut calls = file.call_statements.iter().map(|c| &c.metadata);
    let is_ambiguous = calls.any(|c| {
        c.enclosing_function_name == call.enclosing_function_name
            && c.enclosing_function_hash != call.enclosing_function_hash
    });
    let bindings = bindings_at(object, call, file);
    if object.contains('.') || is_ambiguous || bindings > 1 {
        return None;
    }
    if let Some(class) = call.invoked_on.as_deref().filter(|class| *class != "any") {
        return Some((class, file));
    }
    let own = call.enclosing_function_name.as_ref().and_then(|function| {
        file.assignments.get(&AssignmentKey {
            scope: Scope::Function(function.clone()),
            variable_name: object.to_string(),
        })
    });
    made_class(match own {
        Some(own) => (own, file),
        None if declares(object, file) => declaration(object, file, project_ir, MAX_STEPS)?,
        None => return None,
    })
}

/// The class in `object = Class(..)`, with the file of the assignment.
fn made_class<'a>(
    (assignment, file): (&'a Assignment, &'a TypedFileRecord),
) -> Option<(&'a str, &'a TypedFileRecord)> {
    let value = assignment.value.trim();
    let (class, _) = value.split_once('(')?;
    // Not `Class(..).other()`.
    let mut depth = 0;
    let end = value.find(|c| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        c == ')' && depth == 0
    });
    (end == Some(value.len() - 1)).then_some((class.trim(), file))
}
