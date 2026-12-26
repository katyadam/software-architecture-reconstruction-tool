//! What the parameters of functions stand for: by their annotation, or by what callers pass.

use models::{
    Argument, Parameter, ParsedCallStatement, ParsedCallable,
    ir::{language::Language, project::TypedFileRecord},
};
use statix::python::parser::parse_expression;

use super::{
    library_objects::{LibraryObjects, imports_of},
    place::{Place, module_of, place_of},
};

/// Their types say nothing about an object.
const GENERAL_MODULES: [&str; 5] = ["abc", "collections", "types", "typing", "typing_extensions"];

impl<'a> LibraryObjects<'a> {
    pub(super) fn parameter(&self, parameter: &Parameter, place: Place<'a>, steps: usize) -> bool {
        match &parameter.datatype {
            Some(annotation) => self.annotation(annotation, place.file, steps),
            None => self.is_passed(parameter, place, steps),
        }
    }

    /// `Redis`, `"Redis | None"` or `Optional[redis.Redis]`.
    pub(super) fn annotation(
        &self,
        annotation: &str,
        file: &'a TypedFileRecord,
        steps: usize,
    ) -> bool {
        let Some(module) = module_of(file) else {
            return false;
        };
        let is_general = |name: &str| {
            let root = name.split('.').next().unwrap_or(name);
            let mut imports = imports_of(file, root);
            imports.any(|i| {
                let library = i.orig_module.split('.').next();
                library.is_some_and(|library| GENERAL_MODULES.contains(&library))
            })
        };
        let names = annotation.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '.'));
        let names = names.filter(|n| !n.is_empty() && *n != "None" && !is_general(n));
        let mut names = names.peekable();
        names.peek().is_some()
            && names.all(|n| parse_expression(n).is_some_and(|n| self.value(&n, module, steps)))
    }

    /// Does every call that can be one of the function pass such an object as `parameter`?
    fn is_passed(&self, parameter: &Parameter, place: Place<'a>, steps: usize) -> bool {
        let Some((name, index)) = callee(parameter, place.function) else {
            return false;
        };
        let files = self.files.iter().filter(|file| {
            file.language == Language::Python && !file.language.is_test_path(&file.file_path)
        });
        let last = |path: &'a str| path.rsplit('.').next().unwrap_or(path);
        let mut calls = Vec::new();
        for file in files {
            // By another name, or by who gets it: `Thread(target=go)`.
            let mut imports = file.imports.iter();
            let mut passed = file
                .call_statements
                .iter()
                .flat_map(|c| &c.metadata.arguments);
            if imports.any(|i| i.orig_name == name && i.codeword != name)
                || passed.any(|argument| last(&argument.value) == name)
            {
                return false;
            }
            let own = file.call_statements.iter();
            let own = own.filter(|call| last(&call.metadata.function_name) == name);
            calls.extend(own.map(|call| (file, call)));
        }
        let passes = |(file, call): (&'a TypedFileRecord, &'a ParsedCallStatement)| {
            let passed = passed(&call.metadata.arguments, &parameter.name, index);
            let value = passed.and_then(|a| parse_expression(&a.value));
            let place = place_of(file, call);
            value
                .zip(place)
                .is_some_and(|(v, place)| self.value(&v, place, steps))
        };
        // One can be of a method with the same name, like `send` itself.
        let mut known = calls.iter();
        known.any(|(from, call)| self.calls_by_name(call, name, from, place.file))
            && calls.into_iter().all(passes)
    }

    /// Is `call` in the file `from` surely one of `name` that `file` declares?
    fn calls_by_name(
        &self,
        call: &ParsedCallStatement,
        name: &str,
        from: &TypedFileRecord,
        file: &TypedFileRecord,
    ) -> bool {
        let called = call.metadata.function_name.as_str();
        if std::ptr::eq(from, file) {
            return called.strip_prefix("self.").unwrap_or(called) == name;
        }
        let mut targets = imports_of(from, name).map(|i| self.modules.target_of(i, from));
        called == name && targets.any(|target| target.is_some_and(|t| std::ptr::eq(t, file)))
    }
}

/// The name in calls of `function`, and the position of `parameter` there. `None` for special
/// methods: they are not called by name.
fn callee<'a>(parameter: &Parameter, function: &'a ParsedCallable) -> Option<(&'a str, usize)> {
    let name = function.metadata.name.split('(').next()?;
    let parameters = function.metadata.parameters.iter();
    let mut parameters = parameters.filter(|p| !matches!(p.name.as_str(), "self" | "cls"));
    let index = parameters.position(|p| p.name == parameter.name)?;
    (!name.starts_with("__")).then_some((name, index))
}

/// The argument for the parameter `name` at `index`.
fn passed<'a>(arguments: &'a [Argument], name: &str, index: usize) -> Option<&'a Argument> {
    let is_plain = |a: &Argument| a.assigned_variable.is_empty() && !a.value.starts_with('*');
    let by_position = || {
        arguments
            .get(..=index)?
            .iter()
            .all(is_plain)
            .then(|| &arguments[index])
    };
    let mut named = arguments.iter();
    named
        .find(|a| a.assigned_variable == name)
        .or_else(by_position)
}
