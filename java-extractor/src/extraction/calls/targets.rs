//! Which method of the project a Java call runs, if that is sure.

use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
};

use models::{
    CallStatement, Callable, Import, Namespace, Parameter, ParsedCallable,
    ir::{
        language::Language,
        language_rules::{CallIn, FindCalls},
        project::TypedFileRecord,
    },
};

use crate::{
    extraction::{
        calls::{foreign_calls::Parents, object_types::declared_type},
        constants::supertypes,
        type_imports::{TypeIndex, by_type, resolve},
        type_names::enclosing,
    },
    parsing::calls::split_receiver_and_name,
};

/// Declaring file and path of a type there.
pub(crate) type Type<'a> = (&'a TypedFileRecord, &'a str);

pub(crate) type Method<'a> = (&'a TypedFileRecord, &'a ParsedCallable);

/// A call as written, with the type of each argument if it is known.
pub(crate) struct Call<'c> {
    pub object: Option<&'c str>,
    pub name: &'c str,
    pub arguments: Vec<Option<&'c str>>,
    /// The one to find if the call can run several methods of equal text.
    pub wanted: Option<&'c Callable>,
}

/// More than one method is possible.
struct Unsure;

pub(crate) struct Targets<'a> {
    pub files: &'a [TypedFileRecord],
    pub index: TypeIndex<'a>,
    /// The methods with a body, those of tests only for a test.
    pub(super) by_name: HashMap<&'a str, Vec<Method<'a>>>,
    /// The names of the methods of anonymous classes.
    pub(super) in_anonymous: HashSet<&'a str>,
    pub(super) parents: OnceCell<Parents<'a>>,
}

impl<'a> Targets<'a> {
    /// `asking`: the path of the file whose method or calls are of interest.
    pub fn new(files: &'a [TypedFileRecord], asking: &str) -> Self {
        let is_test = |path: &str| Language::Java.is_test_path(path);
        let mut by_name: HashMap<&str, Vec<Method>> = HashMap::new();
        let mut in_anonymous = HashSet::new();
        let java = files.iter().filter(|f| f.language == Language::Java);
        let java: Vec<_> = java.collect();
        let from_test = is_test(asking);
        let running = |file: &&&TypedFileRecord| from_test || !is_test(&file.file_path);
        for file in java.iter().filter(running) {
            let anonymous = &file.declared_types.anonymous;
            for method in &file.callables {
                let Callable { name, hash, .. } = &method.metadata;
                if anonymous.contains_key(hash) {
                    in_anonymous.insert(simple_name(name));
                } else if !method.ast.statements.is_empty() {
                    let methods = by_name.entry(simple_name(name)).or_default();
                    methods.push((*file, method));
                }
            }
        }
        Self {
            files,
            index: by_type(&java),
            by_name,
            in_anonymous,
            parents: OnceCell::new(),
        }
    }

    /// The method that `call`, written in `caller`, runs.
    pub fn target(&self, call: &Call, caller: &Callable) -> Option<Method<'a>> {
        if !self.by_name.contains_key(call.name) {
            return None;
        }
        let file = self
            .files
            .iter()
            .find(|f| f.file_path == caller.file_path)?;
        let own = own_type(caller, file);
        // `import static a.T.name;`
        let static_owner = |import: &Import| {
            let owner = import.orig_module.rsplit_once('.')?.0;
            let (file, path) =
                resolve(owner, file, &self.index).filter(|_| import.codeword == call.name)?;
            Some((file, declared(file, &path)?))
        };
        let types: Vec<Type> = match call.object {
            // Also a method of a class around it.
            None => enclosing(own?)
                .filter_map(|path| Some((file, declared(file, path)?)))
                .chain(file.imports.iter().filter_map(static_owner))
                .collect(),
            Some("this") => vec![(file, own?)],
            Some(object) => vec![self.type_of(object, caller, file)?],
        };
        let mut found = types.into_iter().map(|class| self.method_of(class, call));
        found.find_map(Result::transpose)?.ok()
    }

    /// The type of the variable or field `object`, or the type of that name.
    fn type_of(
        &self,
        object: &str,
        caller: &Callable,
        file: &'a TypedFileRecord,
    ) -> Option<Type<'a>> {
        let written = declared_type(object, caller, file)?;
        let (file, path) = resolve(written.as_deref().unwrap_or(object), file, &self.index)?;
        Some((file, declared(file, &path)?))
    }

    /// The method that `call` runs on an object of `class` or of one of its subtypes.
    fn method_of(&self, class: Type<'a>, call: &Call) -> Result<Option<Method<'a>>, Unsure> {
        let mut found = self.inherited(class, call, &mut Vec::new())?;
        for (file, method) in &self.by_name[call.name] {
            if !fits(&method.metadata.parameters, &call.arguments) {
                continue;
            }
            for path in paths_of(&method.metadata, file) {
                if !self.is_subtype((file, path), class) {
                    continue;
                }
                let own = self.declared_by((file, path), call)?;
                found = either(found, own, call)?;
            }
        }
        Ok(found)
    }

    /// The method that `class` declares or inherits.
    fn inherited(
        &self,
        class: Type<'a>,
        call: &Call,
        seen: &mut Vec<Type<'a>>,
    ) -> Result<Option<Method<'a>>, Unsure> {
        // Copies of a class that extend one of the same name lead back to each other.
        if seen.iter().any(|known| is_same_type(*known, class)) {
            return Ok(None);
        }
        seen.push(class);
        if let Some(own) = self.declared_by(class, call)? {
            return Ok(Some(own));
        }
        let mut found: Option<Method> = None;
        for parent in supertypes(class.1, class.0, &self.index) {
            let method = self.inherited(parent, call, seen)?;
            found = either(found, method, call)?;
        }
        Ok(found)
    }

    fn declared_by(
        &self,
        (file, path): Type<'a>,
        call: &Call,
    ) -> Result<Option<Method<'a>>, Unsure> {
        let methods = self.by_name[call.name].iter().copied();
        let methods: Vec<Method> = methods
            .filter(|(declaring, _)| std::ptr::eq(*declaring, file))
            .filter(|(_, m)| last_part(path) == class_of(&m.metadata))
            .filter(|(_, m)| fits(&m.metadata.parameters, &call.arguments))
            .collect();
        match &methods[..] {
            [] => Ok(None),
            // A method does not tell which of two types of that name it is in.
            [method, ..] if paths_of(&method.1.metadata, file).count() != 1 => Err(Unsure),
            [method] => Ok(Some(*method)),
            // `URI.create(text)` stands as `text` in the arguments.
            _ if methods.iter().any(|(_, m)| takes_uri(&m.metadata)) => Err(Unsure),
            // Java takes the one with exactly these types.
            _ => {
                let is_exact = |(_, m): &&Method| {
                    let types = m.metadata.parameters.iter().map(|p| p.datatype.as_deref());
                    call.arguments.iter().all(Option::is_some)
                        && types.eq(call.arguments.iter().copied())
                };
                let exact = methods.iter().find(is_exact);
                exact.map(|method| Some(*method)).ok_or(Unsure)
            }
        }
    }

    fn is_subtype(&self, class: Type<'a>, parent: Type<'a>) -> bool {
        let mut seen: Vec<Type> = Vec::new();
        let mut pending = supertypes(class.1, class.0, &self.index);
        while let Some(above) = pending.pop() {
            if is_same_type(above, parent) {
                return true;
            }
            if !seen.iter().any(|known| is_same_type(*known, above)) {
                seen.push(above);
                pending.extend(supertypes(above.1, above.0, &self.index));
            }
        }
        false
    }
}

/// The calls of the project by name, to find those that run a method.
pub(crate) struct Callers<'a> {
    files: &'a [TypedFileRecord],
    /// With the object as written.
    by_name: HashMap<&'a str, Vec<(&'a str, CallIn<'a>)>>,
    /// The methods that a call can run, and those that one in a test can run.
    running: OnceCell<Targets<'a>>,
    tested: OnceCell<Targets<'a>>,
}

impl<'a> Callers<'a> {
    pub fn new(files: &'a [TypedFileRecord]) -> Self {
        let mut by_name: HashMap<&str, Vec<(&str, CallIn)>> = HashMap::new();
        for file in files.iter().filter(|f| f.language == Language::Java) {
            for call in &file.call_statements {
                if let Some((object, name)) = split_receiver_and_name(&call.metadata.function_name)
                {
                    by_name
                        .entry(name)
                        .or_default()
                        .push((object, (file, call)));
                }
            }
        }
        Self {
            files,
            by_name,
            running: OnceCell::new(),
            tested: OnceCell::new(),
        }
    }
}

impl<'a> FindCalls<'a> for Callers<'a> {
    fn calls_of(&self, callee: &Callable) -> Vec<CallIn<'a>> {
        let name = simple_name(&callee.name);
        let targets = match Language::Java.is_test_path(&callee.file_path) {
            true => &self.tested,
            false => &self.running,
        };
        let runs = |object: &str, file: &TypedFileRecord, call: &CallStatement| {
            if call.arguments.len() != callee.parameters.len() {
                return false;
            }
            let written = Call {
                wanted: Some(callee),
                object: Some(object).filter(|object| !object.is_empty()),
                name,
                arguments: (call.arguments.iter())
                    .map(|a| a.datatype.as_deref())
                    .collect(),
            };
            let targets = targets.get_or_init(|| Targets::new(self.files, &callee.file_path));
            let target = caller_of(call, file).and_then(|c| targets.target(&written, &c));
            target.is_some_and(|(_, method)| method.metadata == *callee)
        };
        let named = self.by_name.get(name).into_iter().flatten();
        named
            .filter(|(object, (file, call))| runs(object, file, &call.metadata))
            .map(|(_, call)| *call)
            .collect()
    }
}

/// The parameters of `callee` that `call` passes, with the source text of each value. `None` if
/// the numbers differ, or for `String... names`.
pub(crate) fn passed_arguments(
    callee: &Callable,
    call: &CallStatement,
) -> Option<Vec<(String, String)>> {
    if callee.parameters.len() != call.arguments.len() || callee.parameters.iter().any(is_variadic)
    {
        return None;
    }
    let names = callee.parameters.iter().map(|p| p.name.clone());
    let values = call.arguments.iter().map(|a| a.value.trim().to_string());
    let without_quotes = |value: String| match value.as_str() {
        "\"\"" => String::new(),
        _ => value,
    };
    Some(names.zip(values.map(without_quotes)).collect())
}

/// The method around `call`, named as its assignments are.
fn caller_of(call: &CallStatement, file: &TypedFileRecord) -> Option<Callable> {
    let hash = call.enclosing_function_hash.as_ref()?;
    let caller = file.callables.iter().find(|m| m.metadata.hash == *hash)?;
    Some(Callable {
        name: call.enclosing_function_name.clone()?,
        // Classes with equal methods share the hash.
        namespace: Namespace::Class(call.enclosing_class_name.clone()?),
        ..caller.metadata.clone()
    })
}

/// The type around `method`. `None` in an anonymous class, which can have the called method
/// itself, and if two types have that name.
pub(super) fn own_type<'a>(method: &Callable, file: &'a TypedFileRecord) -> Option<&'a str> {
    if (file.declared_types.anonymous).contains_key(&method.hash) {
        return None;
    }
    let mut paths = paths_of(method, file);
    paths.next().filter(|_| paths.next().is_none())
}

/// The types of `file` that `method` can stand in.
pub(crate) fn paths_of<'a>(
    method: &Callable,
    file: &'a TypedFileRecord,
) -> impl Iterator<Item = &'a str> {
    let class = class_of(method).to_string();
    let paths = file.declared_types.constants.keys().map(String::as_str);
    paths.filter(move |path| last_part(path) == class)
}

pub(crate) fn declared<'a>(file: &'a TypedFileRecord, path: &str) -> Option<&'a str> {
    let (path, _) = file.declared_types.constants.get_key_value(path)?;
    Some(path)
}

/// Can `arguments` be passed? One of an unknown type fits all, but a text is no number.
pub(crate) fn fits(parameters: &[Parameter], arguments: &[Option<&str>]) -> bool {
    let is_text = |datatype: &str| datatype == "String";
    let is_number = |datatype: &str| {
        matches!(
            datatype,
            "byte" | "short" | "int" | "long" | "float" | "double" | "boolean" | "char"
        )
    };
    let differ = |a: &str, b: &str| is_text(a) && is_number(b) || is_number(a) && is_text(b);
    parameters.len() == arguments.len()
        && !parameters.iter().any(is_variadic)
        && parameters.iter().zip(arguments).all(|(p, argument)| {
            let types = p.datatype.as_deref().zip(*argument);
            types.is_none_or(|(parameter, argument)| !differ(parameter, argument))
        })
}

fn is_variadic(parameter: &Parameter) -> bool {
    let datatype = parameter.datatype.as_deref().unwrap_or_default();
    datatype.contains("...") || parameter.name.contains("...")
}

/// The method that `call` runs if it can run both. Methods of equal text do the same.
// ponytail: not if each reads a constant of its own class; compare what they read if that shows up.
fn either<'a>(
    found: Option<Method<'a>>,
    other: Option<Method<'a>>,
    call: &Call,
) -> Result<Option<Method<'a>>, Unsure> {
    let (Some((_, a)), Some((_, b))) = (found, other) else {
        return Ok(found.or(other));
    };
    match a.metadata.has_text_of(&b.metadata) {
        true if call.wanted == Some(&b.metadata) => Ok(other),
        true => Ok(found),
        false => Err(Unsure),
    }
}

pub(crate) fn is_same_type(a: Type, b: Type) -> bool {
    std::ptr::eq(a.0, b.0) && a.1 == b.1
}

pub(crate) fn class_of(method: &Callable) -> &str {
    let (Namespace::Class(name) | Namespace::Module(name)) = &method.namespace;
    name
}

pub(crate) fn last_part(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// `void emit(String topic)` -> `emit`
pub(crate) fn simple_name(header: &str) -> &str {
    let before = header.split('(').next().unwrap_or(header);
    before.split_whitespace().next_back().unwrap_or(before)
}

fn takes_uri(method: &Callable) -> bool {
    let mut types = method.parameters.iter().map(|p| p.datatype.as_deref());
    types.any(|datatype| matches!(datatype, Some("URI" | "URL")))
}
