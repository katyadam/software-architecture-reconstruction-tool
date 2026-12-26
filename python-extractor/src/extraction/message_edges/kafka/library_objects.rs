//! Which objects are surely made by a library that has nothing to do with Kafka.

use models::{
    Import, Namespace, ParsedCallStatement, ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{
    bindings::values_of,
    or_value::OR_CALL,
    python::parser::{AWAIT_CALL, ENTERED, KEYWORD, parse_expression},
    symbolic::is_none,
};

use crate::extraction::{
    entities::attributes::{ALL_ATTRIBUTES, rebound},
    module::MODULE_CALLABLE_NAME,
    module_imports::Modules,
};

/// Longest chain of names that is followed.
pub(super) const MAX_STEPS: usize = 8;

/// In the names of Kafka clients and of what makes them.
const KAFKA_WORDS: [&str; 2] = ["kafka", "producer"];
/// How the modules of libraries start that reach topics under another name.
const KAFKA_MODULES: [&str; 4] = ["dapr", "faststream", "faust", "quix"];
/// Methods that hand out what others put into the object.
const HANDS_OUT: [&str; 7] = [
    "acquire",
    "get",
    "get_nowait",
    "pop",
    "popleft",
    "result",
    "run_until_complete",
];

/// Code of this function, for an object of this class.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub file: &'a TypedFileRecord,
    pub function: &'a ParsedCallable,
    pub class: Option<&'a str>,
}

/// In all methods, `true` means that it is sure. Each value that a name can have counts.
pub(super) struct LibraryObjects<'a> {
    pub files: &'a [TypedFileRecord],
    pub modules: Modules<'a>,
}

impl<'a> LibraryObjects<'a> {
    pub(super) fn value(&self, value: &Expr, place: Place<'a>, steps: usize) -> bool {
        let Some(steps) = steps.checked_sub(1) else {
            return false;
        };
        match value {
            Expr::Var(name) => self.variable(name, place, steps),
            // An element of what a call gives: `a, b = Pipe()`.
            Expr::Attr { object, field } if field.parse::<usize>().is_ok() => {
                self.value(object, place, steps)
            }
            Expr::Attr { object, field } => match &**object {
                Expr::Var(name) if name == "self" => self.attribute(field, place, steps),
                object => self.member(object, field, place),
            },
            Expr::StructLiteral {
                type_name: Some(name),
                fields,
            } if name == ENTERED => fields.iter().all(|(_, v)| self.value(v, place, steps)),
            Expr::Call { name, args, .. } if name == AWAIT_CALL || name == OR_CALL => {
                !args.is_empty() && args.iter().all(|arg| self.value(arg, place, steps))
            }
            Expr::Call {
                name,
                receiver,
                args,
            } => {
                let is_made_there = match receiver {
                    None => self.variable(name, place, steps),
                    Some(object) => self.value(object, place, steps),
                };
                is_made_there
                    && !is_kafka(name)
                    && !HANDS_OUT.contains(&name.as_str())
                    && !args.iter().any(|arg| self.passes_own(arg, place))
            }
            _ => false,
        }
    }

    /// Can a library give back what `argument` is, or what it makes? `Depends(get_producer)`.
    fn passes_own(&self, argument: &Expr, place: Place<'a>) -> bool {
        let is_own = |name: &str| {
            let is_constant = name.chars().all(|c| !c.is_lowercase());
            let mut imports = place.file.imports.iter().filter(|i| i.codeword == name);
            is_kafka(name)
                || is_declared(place.file, name)
                || !is_constant && imports.any(|i| !self.modules.is_library(&i.orig_module))
        };
        match argument {
            Expr::Empty => true,
            Expr::Var(name) => name == "self" || is_own(name),
            Expr::Literal(text) => is_kafka(text),
            // `settings.url` is a value more often than an object.
            Expr::Attr { object, field } => {
                is_kafka(field)
                    || matches!(**object, Expr::Call { .. }) && self.passes_own(object, place)
            }
            Expr::Call {
                name,
                receiver,
                args,
            } => {
                receiver.is_none() && is_own(name)
                    || is_kafka(name)
                    || receiver.iter().any(|r| self.passes_own(r, place))
                    || args.iter().any(|arg| self.passes_own(arg, place))
            }
            Expr::StructLiteral { type_name, fields } => {
                // `timeout=0.5` and `header={..}` are not read either.
                let is_option = type_name.as_deref() == Some(KEYWORD);
                let mut values = fields.iter().map(|(_, value)| value);
                values.any(|v| !(is_option && *v == Expr::Empty) && self.passes_own(v, place))
            }
            Expr::Concat(left, right) => {
                self.passes_own(left, place) || self.passes_own(right, place)
            }
            Expr::Joined { vals } => vals.iter().any(|v| self.passes_own(v, place)),
        }
    }

    fn variable(&self, name: &str, place: Place<'a>, steps: usize) -> bool {
        let Place { file, function, .. } = place;
        let values = known_values(function, name);
        let mut parameters = function.metadata.parameters.iter();
        let parameter = parameters.find(|p| p.name == name);
        if values.is_empty() && parameter.is_none() {
            let is_around = |c: &&ParsedCallable| {
                let mut nested = c.ast.nested.iter();
                nested.any(|n| n.hash == function.metadata.hash)
            };
            return match file.callables.iter().find(is_around) {
                Some(function) => self.variable(name, Place { function, ..place }, steps),
                None => self.module_variable(name, file, steps),
            };
        }
        !is_changed_unseen(file, name)
            && parameter.is_none_or(|p| self.parameter(p, place, steps))
            && self.are_foreign(&values, place, steps)
    }

    fn are_foreign(&self, values: &[Option<&Expr>], place: Place<'a>, steps: usize) -> bool {
        let mut values = values.iter();
        values.all(|value| value.is_some_and(|value| self.value(value, place, steps)))
    }

    /// What the module `file` calls `name`.
    fn module_variable(&self, name: &str, file: &'a TypedFileRecord, steps: usize) -> bool {
        let (Some(place), Some(steps)) = (module_of(file), steps.checked_sub(1)) else {
            return false;
        };
        let values = known_values(place.function, name);
        let imports: Vec<&Import> = imports_of(file, name).collect();
        (!values.is_empty() || !imports.is_empty())
            && !is_declared(file, name)
            && !is_changed_unseen(file, name)
            && !self.is_set_outside(name)
            && self.are_foreign(&values, place, steps)
            && imports.into_iter().all(|i| self.import(i, file, steps))
    }

    fn import(&self, import: &Import, file: &TypedFileRecord, steps: usize) -> bool {
        let Import {
            orig_module,
            orig_name,
            ..
        } = import;
        if self.modules.is_library(orig_module) {
            let is_kafka_module = KAFKA_MODULES.iter().any(|m| orig_module.starts_with(m));
            return !is_kafka_module && !is_kafka(orig_module) && !is_kafka(orig_name);
        }
        let module = self.modules.target_of(import, file);
        module.is_some_and(|m| self.module_variable(orig_name, m, steps))
    }

    /// `module.name`, or an attribute that a library gives its own object.
    fn member(&self, object: &Expr, name: &str, place: Place<'a>) -> bool {
        let Some(object) = path(object) else {
            return false;
        };
        let root = object.split('.').next().unwrap_or(&object);
        let is_library = |i: &Import| {
            self.modules.is_library(&i.orig_module) && self.import(i, place.file, MAX_STEPS)
        };
        let mut imports = imports_of(place.file, &object).peekable();
        !is_kafka(name)
            && !self.is_set_outside(name)
            && !is_bound_in(place.function, root)
            && module_of(place.file).is_some_and(|m| !is_bound_in(m.function, root))
            && imports.peek().is_some()
            && imports.all(is_library)
    }

    /// `self.name` in an object of the class.
    fn attribute(&self, name: &str, place: Place<'a>, steps: usize) -> bool {
        let Place { file, .. } = place;
        let Some((class, declared)) = place
            .class
            .and_then(|class| file.declared_types.classes.get_key_value(class))
        else {
            return false;
        };
        let own = format!("self.{name}");
        let methods = file
            .callables
            .iter()
            .filter(|c| matches!(&c.metadata.namespace, Namespace::Class(other) if other == class));
        let set = methods.map(|m| (m, known_values(m, &own)));
        let set: Vec<_> = set.filter(|(_, values)| !values.is_empty()).collect();
        let in_class = declared.variables.iter().filter(|(n, _)| n == name);
        let in_class: Vec<_> = in_class.map(|(_, v)| parse_expression(v)).collect();
        let in_class = in_class.iter().filter(|v| !v.as_ref().is_some_and(is_none));
        let in_class: Vec<_> = in_class.map(Option::as_ref).collect();
        (!in_class.is_empty() || !set.is_empty())
            && !(declared.unread.contains(name) || declared.unread.contains(ALL_ATTRIBUTES))
            && !is_typed_kafka(file, &own)
            && !self.is_set_outside(name)
            && module_of(file).is_some_and(|m| self.are_foreign(&in_class, m, steps))
            && set.into_iter().all(|(function, values)| {
                self.are_foreign(&values, Place { function, ..place }, steps)
            })
    }

    /// Does code set the attribute `name` of an object that is not its own?
    fn is_set_outside(&self, name: &str) -> bool {
        let mut files = self.files.iter();
        files.any(|file| file.declared_types.assigned.contains(name))
    }
}

pub(super) fn place_of<'a>(
    file: &'a TypedFileRecord,
    call: &'a ParsedCallStatement,
) -> Option<Place<'a>> {
    let class = call.metadata.enclosing_class_name.as_deref();
    let Some(hash) = &call.metadata.enclosing_function_hash else {
        return module_of(file);
    };
    let mut callables = file.callables.iter();
    let function = callables.find(|c| c.metadata.hash == *hash)?;
    Some(Place {
        file,
        function,
        class,
    })
}

pub(super) fn module_of(file: &TypedFileRecord) -> Option<Place<'_>> {
    let mut callables = file.callables.iter();
    let function = callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME)?;
    Some(Place {
        file,
        function,
        class: None,
    })
}

/// The values other than `None` that `function` gives `name`.
fn known_values<'a>(function: &'a ParsedCallable, name: &str) -> Vec<Option<&'a Expr>> {
    let values = values_of(&function.ast.statements, name).into_iter();
    values.filter(|v| !v.is_some_and(is_none)).collect()
}

/// Does `function` have its own `name`?
pub(super) fn is_bound_in(function: &ParsedCallable, name: &str) -> bool {
    let mut parameters = function.metadata.parameters.iter();
    !known_values(function, name).is_empty() || parameters.any(|p| p.name == name)
}

/// The imports that bind `name`, which can have dots.
pub(super) fn imports_of<'f>(
    file: &'f TypedFileRecord,
    name: &str,
) -> impl Iterator<Item = &'f Import> {
    // `import a.b` binds `a`.
    let parent = format!("{name}.");
    file.imports.iter().filter(move |i| {
        parent.strip_suffix('.') == Some(&i.codeword) || i.codeword.starts_with(&parent)
    })
}

/// Does `file` declare a function or class `name`?
fn is_declared(file: &TypedFileRecord, name: &str) -> bool {
    let mut callables = file.callables.iter();
    file.declared_types.classes.contains_key(name)
        || callables.any(|c| c.metadata.name.split('(').next() == Some(name))
}

/// Can `name` have a value that the statements of its function do not show?
fn is_changed_unseen(file: &TypedFileRecord, name: &str) -> bool {
    file.declared_types.assigned.contains(&rebound(name)) || is_typed_kafka(file, name)
}

/// `name: KafkaProducer = ..`
fn is_typed_kafka(file: &TypedFileRecord, name: &str) -> bool {
    let mut assignments = file.assignments.values();
    assignments.any(|a| a.variable_name == name && is_kafka(&a.variable_type))
}

fn is_kafka(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    KAFKA_WORDS.iter().any(|word| name.contains(word))
}

/// `a.b.c`
fn path(value: &Expr) -> Option<String> {
    match value {
        Expr::Var(name) => Some(name.clone()),
        Expr::Attr { object, field } => Some(format!("{}.{field}", path(object)?)),
        _ => None,
    }
}
