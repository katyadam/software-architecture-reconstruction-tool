//! Which objects are surely made by a library that has nothing to do with Kafka.

use models::{
    Import, ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord, syntax::DeclaredClass},
};
use statix::{
    or_value::OR_CALL,
    python::parser::{AWAIT_CALL, ENTERED, KEYWORD},
};

use super::place::{Place, around, is_bound, known_values, module_of, scopes};
use crate::extraction::{
    entities::attributes::{ALL_ATTRIBUTES, rebound},
    module_imports::Modules,
};

/// Longest chain of names that is followed.
pub(super) const MAX_STEPS: usize = 8;

/// In the names of Kafka clients and of what makes them.
const KAFKA_WORDS: [&str; 2] = ["kafka", "producer"];
/// How the modules of libraries start that reach topics under another name.
const KAFKA_MODULES: [&str; 5] = ["dapr", "faststream", "faust", "kstreams", "quix"];
/// Library calls that hand out what the project put in, as those that start with `get`.
const HANDS_OUT: [&str; 9] = [
    "acquire",
    "import_module",
    "lookup",
    "pop",
    "popleft",
    "provide",
    "resolve",
    "result",
    "run_until_complete",
];

/// Methods, and the values that each gives an attribute; `None` for one that is not read.
type SetByMethods<'a> = Vec<(&'a ParsedCallable, Vec<Option<&'a Expr>>)>;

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
                    && !name.starts_with("get")
                    && !HANDS_OUT.contains(&name.as_str())
                    && !args.iter().any(|arg| self.passes_own(arg, place, steps))
            }
            _ => false,
        }
    }

    /// Can a library give back what `argument` is, or what it makes? `Depends(get_producer)`.
    // ponytail: a parameter does not count, or no `connect(url)` would be foreign.
    fn passes_own(&self, argument: &Expr, place: Place<'a>, steps: usize) -> bool {
        let Some(steps) = steps.checked_sub(1) else {
            return true;
        };
        let passes = |value: &Expr| self.passes_own(value, place, steps);
        match argument {
            Expr::Empty => true,
            Expr::Var(name) => name == "self" || self.is_own(name, place, steps),
            Expr::Literal(text) => is_kafka(text),
            // `settings.url` is a value more often than an object.
            Expr::Attr { object, field } => match &**object {
                _ if is_kafka(field) || is_declared(place.file, field) => true,
                Expr::Var(name) if name == "self" => {
                    let class = place.class.unwrap_or_default();
                    let set = self.set_by_methods(place.file, class, field);
                    let mut values = set.into_iter().flatten().flat_map(|(_, values)| values);
                    values.any(|value| value.is_some_and(passes))
                }
                Expr::Var(module) => imports_of(place.file, module)
                    .filter_map(|i| self.modules.target_of(i, place.file))
                    .any(|module| is_declared(module, field)),
                object => matches!(object, Expr::Call { .. }) && passes(object),
            },
            Expr::Call {
                name,
                receiver,
                args,
            } => {
                receiver.is_none() && self.is_own(name, place, steps)
                    || is_kafka(name)
                    || receiver.iter().any(|r| passes(r))
                    || args.iter().any(passes)
            }
            Expr::StructLiteral { type_name, fields } => {
                // `timeout=0.5` and `header={..}` are not read either.
                let is_option = type_name.as_deref() == Some(KEYWORD);
                let mut values = fields.iter().map(|(_, value)| value);
                values.any(|v| !(is_option && *v == Expr::Empty) && passes(v))
            }
            Expr::Concat(left, right) => passes(left) || passes(right),
            Expr::Joined { vals } => vals.iter().any(passes),
        }
    }

    /// Is `name` a function, a class or an object of the project?
    fn is_own(&self, name: &str, place: Place<'a>, steps: usize) -> bool {
        let Some(steps) = steps.checked_sub(1) else {
            return true;
        };
        let file = place.file;
        let is_own_value = |function: &'a ParsedCallable| {
            let place = Place { function, ..place };
            let mut values = known_values(function, name).into_iter();
            values.any(|v| v.is_none_or(|v| self.passes_own(v, place, steps)))
        };
        let is_own_import = |import: &Import| {
            let target = self.modules.target_of(import, file).and_then(module_of);
            !self.modules.is_library(&import.orig_module)
                && target.is_none_or(|module| self.is_own(&import.orig_name, module, steps))
        };
        is_kafka(name)
            || is_declared(file, name)
            || is_typed_kafka(file, name)
            || scopes(place).into_iter().any(is_own_value)
            || imports_of(file, name).any(is_own_import)
    }

    fn variable(&self, name: &str, place: Place<'a>, steps: usize) -> bool {
        let Place { file, function, .. } = place;
        let values = known_values(function, name);
        let mut parameters = function.metadata.parameters.iter();
        let parameter = parameters.find(|p| p.name == name);
        if values.is_empty() && parameter.is_none() {
            let mut around = around(place).peekable();
            return match around.peek() {
                Some(_) => {
                    around.all(|function| self.variable(name, Place { function, ..place }, steps))
                }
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
            // The settings of Django and others are those of the project.
            i.orig_name != "settings"
                && self.modules.is_library(&i.orig_module)
                && self.import(i, place.file, MAX_STEPS)
        };
        let mut imports = imports_of(place.file, &object).peekable();
        !is_kafka(name)
            && !self.is_set_outside(name)
            && !is_bound(root, place)
            && imports.peek().is_some()
            && imports.all(is_library)
    }

    /// `self.name` in an object of the class.
    fn attribute(&self, name: &str, place: Place<'a>, steps: usize) -> bool {
        let Some(class) = place.class else {
            return false;
        };
        let values = self.set_by_methods(place.file, class, name);
        values.is_some_and(|set| {
            !set.is_empty()
                && set.into_iter().all(|(function, values)| {
                    self.are_foreign(&values, Place { function, ..place }, steps)
                })
        })
    }

    /// The values that the methods of `class` give `self.name`; `None` if it can have others.
    pub(super) fn set_by_methods(
        &self,
        file: &'a TypedFileRecord,
        class: &str,
        name: &str,
    ) -> Option<SetByMethods<'a>> {
        let own = format!("self.{name}");
        let set = |file: &'a TypedFileRecord, class: &DeclaredClass| {
            let methods = file.callables.iter();
            let methods = methods.filter(|c| class.has_method(&c.metadata.hash));
            let set = methods.map(|m| (m, known_values(m, &own)));
            let set: SetByMethods = set.filter(|(_, values)| !values.is_empty()).collect();
            set
        };
        let is_replaced = |file: &'a TypedFileRecord| {
            let mut classes = file.declared_types.classes.values();
            classes.any(|other| {
                let mut bases = other.bases.iter();
                bases.any(|base| base.rsplit('.').next() == Some(class))
                    && (has_variable(other, name) || !set(file, other).is_empty())
            })
        };
        let declared = file.declared_types.classes.get(class)?;
        let is_sure = !declared.unread.contains(name)
            && !declared.unread.contains(ALL_ATTRIBUTES)
            && !has_variable(declared, name)
            && !is_typed_kafka(file, name)
            && !is_typed_kafka(file, &own)
            && !self.is_set_outside(name)
            && !self.files.iter().any(is_replaced);
        is_sure.then(|| set(file, declared))
    }

    /// Does code set the attribute `name` of an object that is not its own?
    fn is_set_outside(&self, name: &str) -> bool {
        let mut files = self.files.iter();
        files.any(|file| file.declared_types.assigned.contains(name))
    }
}

/// Does the body of `class` give `name` a value other than `None`? It can be a `field(..)`.
fn has_variable(class: &DeclaredClass, name: &str) -> bool {
    let mut variables = class.variables.iter();
    variables.any(|(other, value)| other == name && value != "None")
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
pub(super) fn is_changed_unseen(file: &TypedFileRecord, name: &str) -> bool {
    file.declared_types.assigned.contains(&rebound(name)) || is_typed_kafka(file, name)
}

/// `name: KafkaProducer = ..`
fn is_typed_kafka(file: &TypedFileRecord, name: &str) -> bool {
    let mut assignments = file.assignments.values();
    assignments.any(|a| a.variable_name == name && is_kafka(&a.variable_type))
}

pub(super) fn is_kafka(name: &str) -> bool {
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
