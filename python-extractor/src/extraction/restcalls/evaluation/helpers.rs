//! What the call of a helper runs in Python, and with which values.

use std::{path::Path, rc::Rc};

use models::{
    Callable, Import, Namespace, Parameter, ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{
    expr::{flatten_attr_to_dot_key, text_default},
    python::parser::KEYWORD,
};

use super::{
    names::{Class, Names, is_same},
    scope::Scope,
};

/// Start of the keys of bound methods; no source name starts like this.
pub(super) const KEY: &str = "$helper:";

/// A helper and the class of its object.
pub(super) struct Helper<'a> {
    pub(super) file: &'a TypedFileRecord,
    pub(super) class: Option<Class<'a>>,
    pub(super) callable: &'a ParsedCallable,
}

impl Helper<'_> {
    pub(super) fn key(&self) -> String {
        let (file, class) = self
            .class
            .map_or(("", ""), |(file, class)| (&file.file_path, class));
        let own = &self.callable.metadata;
        format!("{KEY}{file}:{class}:{}:{}", own.file_path, own.hash)
    }
}

impl<'a> Names<'a> {
    /// What `super().name()` runs. In an inherited helper, it depends on all bases of the object.
    fn inherited(&self, name: &str, scope: &Scope<'a>) -> Option<Helper<'a>> {
        let (file, class) = scope.class?;
        let declared = file.declared_types.classes.get(class)?;
        let is_own = |helper: &ParsedCallable| declared.has_method(&helper.metadata.hash);
        if !scope.helper.is_none_or(is_own) {
            return None;
        }
        let ((file, _), callable) = self.super_method_of((file, class), name)?;
        Some(Helper {
            file,
            class: scope.class,
            callable,
        })
    }

    /// What a call of `name` on `object` runs, if that is sure.
    pub(super) fn helper(
        &self,
        name: &str,
        object: Option<&Expr>,
        scope: &Scope<'a>,
    ) -> Option<Helper<'a>> {
        let written = match object {
            None => return self.function(name, scope.file),
            _ if is_self(object) => return self.method(scope.class?, name),
            Some(Expr::Call {
                name: class, args, ..
            }) if class == "super" && args.is_empty() => {
                return self.inherited(name, scope);
            }
            Some(Expr::Var(written)) => written.clone(),
            Some(Expr::Attr { object, field }) => flatten_attr_to_dot_key(object, field),
            Some(_) => return None,
        };
        // `C.find(c)` passes the object itself.
        let of_class = |class| {
            let helper = self.method(class, name)?;
            let first = helper.callable.metadata.parameters.first();
            first.is_none_or(|p| p.name != "self").then_some(helper)
        };
        let own = scope.file.declared_types.classes.get_key_value(&written);
        if let Some((class, _)) = own {
            return of_class((scope.file, class));
        }
        let (file, import) = self.imported(&written, scope.file)?;
        if let Some((class, _)) = file.declared_types.classes.get_key_value(&import.orig_name) {
            return of_class((file, class));
        }
        // Any other name is an object of that module.
        is_module(file, import)
            .then(|| own_function(file, name))
            .flatten()
    }

    /// Can `self.name()` run another method, in an object of a subclass?
    pub(super) fn is_replaced(
        &self,
        name: &str,
        class: Class<'a>,
        files: &'a [TypedFileRecord],
    ) -> bool {
        let of = |class| {
            self.method_of(class, name)
                .map(|(_, m)| std::ptr::from_ref(m))
        };
        self.subclasses(class, files)
            .iter()
            .any(|other| of(*other) != of(class))
    }

    /// The classes outside of tests with `class` as a base, also of a base. `files`: those of the
    /// names.
    pub(super) fn subclasses(
        &self,
        class: Class<'a>,
        files: &'a [TypedFileRecord],
    ) -> Rc<Vec<Class<'a>>> {
        let mut known = self.subclasses.borrow_mut();
        let found = known.entry((std::ptr::from_ref(class.0), class.1));
        found
            .or_insert_with(|| Rc::new(self.find_subclasses(class, files)))
            .clone()
    }

    fn find_subclasses(&self, class: Class<'a>, files: &'a [TypedFileRecord]) -> Vec<Class<'a>> {
        let running = files
            .iter()
            .filter(|f| !f.language.is_test_path(&f.file_path));
        let classes = running.flat_map(|file| {
            let declared = file.declared_types.classes.iter();
            let derived = declared.filter(|(_, declared)| !declared.bases.is_empty());
            derived.map(move |(name, _)| (file, name.as_str()))
        });
        let is_derived = |other: &Class<'a>| {
            !is_same(*other, class) && self.lineage(*other).iter().any(|c| is_same(*c, class))
        };
        classes.filter(is_derived).collect()
    }

    fn method(&self, class: Class<'a>, name: &str) -> Option<Helper<'a>> {
        let ((file, _), callable) = self.method_of(class, name)?;
        Some(Helper {
            file,
            class: Some(class),
            callable,
        })
    }

    /// The function that `file` calls `name`: its own, or an imported one.
    fn function(&self, name: &str, file: &'a TypedFileRecord) -> Option<Helper<'a>> {
        if file.callables.iter().any(|c| is_function(c, name)) {
            return own_function(file, name);
        }
        let (file, import) = self.imported(name, file)?;
        own_function(file, &import.orig_name)
    }
}

/// The only function `name` of `file`.
fn own_function<'a>(file: &'a TypedFileRecord, name: &str) -> Option<Helper<'a>> {
    let mut functions = file.callables.iter().filter(|c| is_function(c, name));
    let callable = functions.next().filter(|_| functions.next().is_none())?;
    Some(Helper {
        file,
        class: None,
        callable,
    })
}

fn is_function(callable: &ParsedCallable, name: &str) -> bool {
    matches!(callable.metadata.namespace, Namespace::Module(_))
        && simple_name(&callable.metadata) == name
}

/// Does `import` name the module or package `file`, not something in it?
pub(super) fn is_module(file: &TypedFileRecord, import: &Import) -> bool {
    let module = import.orig_module.trim_start_matches('.').replace('.', "/");
    let path = format!("/{}", file.file_path.trim_end_matches(".py"));
    let path = path.trim_end_matches("/__init__");
    import.orig_name.is_empty()
        || Path::new(path).ends_with(Path::new(&module).join(&import.orig_name))
}

pub(super) fn is_self(object: Option<&Expr>) -> bool {
    matches!(object, Some(Expr::Var(name)) if name == "self" || name == "cls")
}

pub(super) fn simple_name(callable: &Callable) -> &str {
    let name = callable.name.split('(').next().unwrap_or_default();
    name.trim()
}

/// The value of each of `parameters` in a call with `args`. `None` if they do not fit or are not
/// known one by one, as with `*args`.
pub(super) fn passed(parameters: &[Parameter], args: &[Expr]) -> Option<Vec<Expr>> {
    let mut values: Vec<Option<Expr>> = vec![None; parameters.len()];
    let is_object = |at: usize, name: &str| at == 0 && matches!(name, "self" | "cls");
    let is_marker = |name: &str| name.starts_with('*') || name == "/";
    let named = parameters.iter().map(|p| p.name.as_str()).enumerate();
    let mut positional = named
        .take_while(|(_, name)| !name.starts_with('*'))
        .filter(|(at, name)| !is_object(*at, name) && *name != "/");
    for arg in args {
        let (at, value) = match arg {
            Expr::StructLiteral { type_name, fields } if type_name.as_deref() == Some(KEYWORD) => {
                let (name, value) = fields.first()?;
                let is_other = |p: &Parameter| p.name.starts_with("**") && !name.is_empty();
                match parameters.iter().position(|p| p.name == *name) {
                    None if parameters.iter().any(is_other) => continue,
                    at => (at?, value),
                }
            }
            value => (positional.next()?.0, value),
        };
        values[at] = Some(value.clone());
    }
    let values = values.into_iter().zip(parameters).enumerate();
    values
        .map(|(at, (value, parameter))| match value {
            None if is_object(at, &parameter.name) || is_marker(&parameter.name) => {
                Some(Expr::Empty)
            }
            None => {
                let default = parameter.initial_value.as_ref()?;
                let number = default.parse::<u64>().ok().map(|n| n.to_string());
                let known = text_default(parameter).or(number);
                Some(known.map_or(Expr::Empty, Expr::Literal))
            }
            value => value,
        })
        .collect()
}
