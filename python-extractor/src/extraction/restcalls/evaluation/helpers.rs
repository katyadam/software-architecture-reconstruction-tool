//! What the call of a helper runs in Python, and with which values.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use models::{
    Callable, Import, Namespace, Parameter, ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{
    callees::UNSURE_CALL,
    expr::{flatten_attr_to_dot_key, text_default},
    python::parser::KEYWORD,
};

use super::{
    names::{Class, HelperId, Names},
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

impl<'a> Helper<'a> {
    pub(super) fn key(&self) -> String {
        let (file, class) = self
            .class
            .map_or(("", ""), |(file, class)| (&file.file_path, class));
        let own = &self.callable.metadata;
        format!("{KEY}{file}:{class}:{}:{}", own.file_path, own.hash)
    }

    pub(super) fn runs_on_self(&self) -> bool {
        let first = self.callable.metadata.parameters.first();
        self.class.is_some() && first.is_some_and(|p| p.name == "self")
    }

    pub(super) fn id(&self) -> HelperId<'a> {
        let class = self.class;
        let class = class.map(|(file, class)| (std::ptr::from_ref(file), class));
        (std::ptr::from_ref(self.callable), class)
    }
}

impl<'a> Names<'a> {
    /// What `super().name()` runs. In a helper that a class with several bases inherits, it
    /// depends on all of them.
    fn inherited(&self, name: &str, scope: &Scope<'a>) -> Option<Helper<'a>> {
        let mut lineage = self.lineage(scope.class?).into_iter();
        let mut is_single = true;
        let declaring = lineage.find(|(file, class)| {
            let declared = &file.declared_types.classes[*class];
            let is_own = |helper: &ParsedCallable| declared.has_method(&helper.metadata.hash);
            let is_found = scope.helper.is_none_or(is_own);
            is_single &= is_found || declared.bases.len() == 1;
            is_found
        });
        let declaring = declaring.filter(|_| is_single)?;
        let ((file, _), callable) = self.super_method_of(declaring, name)?;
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
            None if scope.is_variable(name) => return None,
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
        let Some((file, import, orig_name)) = self.imported(&written, scope.file) else {
            return self.shared_function(&written, Some(name), scope.file);
        };
        if let Some((class, _)) = file.declared_types.classes.get_key_value(orig_name) {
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
            .or_insert_with(|| {
                let is_test = |file: &TypedFileRecord| file.language.is_test_path(&file.file_path);
                let derived = self.derived(class, files);
                Rc::new(derived.filter(|(file, _)| !is_test(file)).collect())
            })
            .clone()
    }

    pub(super) fn method(&self, class: Class<'a>, name: &str) -> Option<Helper<'a>> {
        let ((file, _), callable) = self.method_of(class, name)?;
        Some(Helper {
            file,
            class: Some(class),
            callable,
        })
    }

    /// The helper that a bound call names with `key`.
    pub(super) fn helper_of(&self, key: &str) -> Option<Helper<'a>> {
        let (object, own) = key.strip_prefix(KEY)?.split_once(':')?;
        let (class, own) = own.split_once(':')?;
        let (path, hash) = own.rsplit_once(':')?;
        let file_at = |path: &str| self.files.iter().find(|f| f.file_path == path);
        let file = file_at(path)?;
        let class = file_at(object).and_then(|object| {
            let (class, _) = object.declared_types.classes.get_key_value(class)?;
            Some((object, class.as_str()))
        });
        let mut callables = file.callables.iter();
        Some(Helper {
            file,
            class,
            callable: callables.find(|c| c.metadata.hash == hash)?,
        })
    }

    /// The function that `file` calls `name`: its own, or an imported one.
    fn function(&self, name: &str, file: &'a TypedFileRecord) -> Option<Helper<'a>> {
        if file.callables.iter().any(|c| is_function(c, name)) {
            return own_function(file, name);
        }
        match self.imported(name, file) {
            Some((file, _, name)) => own_function(file, name),
            None => self.shared_function(name, None, file),
        }
    }

    /// The function that `importer` knows as `codeword`, or `of_module` in the module of that name,
    /// in the nearest file with the path of the import: shared code can be in any directory.
    fn shared_function(
        &self,
        codeword: &str,
        of_module: Option<&str>,
        importer: &TypedFileRecord,
    ) -> Option<Helper<'a>> {
        let nearness = |file: &TypedFileRecord| {
            let pairs = file.file_path.split('/').zip(importer.file_path.split('/'));
            pairs.take_while(|(a, b)| a == b).count()
        };
        let mut imports = importer.imports.iter().filter(|i| i.codeword == codeword);
        imports.find_map(|import| {
            let mut path = PathBuf::from(import.orig_module.trim_matches('.').replace('.', "/"));
            if of_module.is_some() {
                path.push(&import.orig_name);
            }
            let path = format!("{}.py", path.display().to_string().trim_end_matches('/'));
            let files = self.files.iter();
            let files = files.filter(|f| Path::new(&f.file_path).ends_with(&path));
            let nearest = files.clone().map(nearness).max()?;
            let mut nearest = files.filter(|f| nearness(f) == nearest);
            let file = nearest.next().filter(|_| nearest.next().is_none())?;
            own_function(file, of_module.unwrap_or(&import.orig_name))
        })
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
/// known one by one, as those that only `*args` can pass.
pub(super) fn passed(parameters: &[Parameter], args: &[Expr]) -> Option<Vec<Expr>> {
    let mut values: Vec<Option<Expr>> = vec![None; parameters.len()];
    let is_object = |at: usize, name: &str| at == 0 && matches!(name, "self" | "cls");
    let is_marker = |name: &str| name.starts_with('*') || name == "/";
    let named = parameters.iter().map(|p| p.name.as_str()).enumerate();
    let mut positional = named
        .take_while(|(_, name)| !name.starts_with('*'))
        .filter(|(at, name)| !is_object(*at, name) && *name != "/");
    let mut is_open = false;
    for arg in args {
        let (at, value) = match arg {
            Expr::StructLiteral { type_name, fields } if type_name.as_deref() == Some(KEYWORD) => {
                let (name, value) = fields.first()?;
                let is_other = |p: &Parameter| p.name.starts_with("**");
                match parameters.iter().position(|p| p.name == *name) {
                    None if name.is_empty() => {
                        is_open = true;
                        continue;
                    }
                    None if parameters.iter().any(is_other) => continue,
                    at => (at?, value),
                }
            }
            _ if is_open => return None,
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
            // The function runs, with this value or its default.
            None if is_open => parameter.initial_value.as_ref().map(|_| Expr::Call {
                name: UNSURE_CALL.to_string(),
                receiver: None,
                args: vec![],
            }),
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
