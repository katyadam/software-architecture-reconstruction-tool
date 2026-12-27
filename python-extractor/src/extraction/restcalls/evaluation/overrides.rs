//! Methods that a subclass replaces: which one runs depends on the class of the object.

use std::collections::{BTreeSet, HashMap};

use models::{
    ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord, syntax::DeclaredClass},
};
use statix::python::own_class::{OF_CLASS_CALL, ON_CLASS_CALL};

use super::{
    helpers::{Helper, KEY},
    names::{Class, ClassId, Names},
    returned_objects::returns,
};

/// What subclasses outside of tests change of each class that is a base of one: the names of
/// [`DeclaredClass::replaced`].
type Replaced<'a> = HashMap<ClassId<'a>, BTreeSet<&'a str>>;

/// Fills [`DeclaredClass::replaced`] and [`DeclaredClass::is_extended`].
pub fn mark_replaced(files: &mut [TypedFileRecord]) {
    let marks = marks(files);
    for (file, marks) in files.iter_mut().zip(marks) {
        for (class, (replaced, is_extended)) in file.declared_types.classes.values_mut().zip(marks)
        {
            class.replaced = replaced;
            class.is_extended = is_extended;
        }
    }
}

/// By file and class, in their order.
fn marks(files: &[TypedFileRecord]) -> Vec<Vec<(BTreeSet<String>, bool)>> {
    let names = Names::new(files, vec![]);
    let replaced = find_replaced(&names, files);
    let mark = |class| {
        // A subclass has what is replaced of its bases.
        let lineage = match replaced.is_empty() {
            true => vec![],
            false => names.lineage(class),
        };
        let found = lineage
            .iter()
            .filter_map(|base| replaced.get(&id_of(*base)));
        let found = found.flatten().map(|name| name.to_string());
        (found.collect(), replaced.contains_key(&id_of(class)))
    };
    let marks = files.iter().map(|file| {
        let classes = file.declared_types.classes.keys();
        classes.map(|name| mark((file, name.as_str()))).collect()
    });
    marks.collect()
}

fn find_replaced<'a>(names: &Names<'a>, files: &'a [TypedFileRecord]) -> Replaced<'a> {
    let mut calls: HashMap<ClassId, BTreeSet<&str>> = HashMap::new();
    let mut replaced = Replaced::new();
    let running = names.lineages(files).iter().filter(|lineage| {
        let (file, _) = lineage[0];
        !file.language.is_test_path(&file.file_path)
    });
    for lineage in running {
        for (at, base) in lineage.iter().enumerate().skip(1) {
            let id = id_of(*base);
            let called = calls.entry(id).or_insert_with(|| own_calls(*base));
            let method = |class, name| {
                let method = names.method_of(class, name);
                method.map(|(_, method)| std::ptr::from_ref(method))
            };
            let methods = called.iter().copied();
            let methods = methods.filter(|name| {
                let own = method(lineage[0], name);
                own != method(*base, name)
                    && (own.is_some() || !names.is_inherited(lineage[0], *base, name))
            });
            let is_declared = |name: &str| {
                let mut nearer = lineage[..at].iter();
                nearer.any(|class| declared(*class).methods.contains_key(name))
            };
            let properties = declared(*base).properties.keys().map(String::as_str);
            let properties = properties.filter(|name| is_declared(name));
            let found = replaced.entry(id).or_default();
            found.extend(methods.chain(properties));
        }
    }
    replaced
}

/// The names of the methods that the class calls on `self`.
fn own_calls<'a>((file, class): Class<'a>) -> BTreeSet<&'a str> {
    let calls = file.call_statements.iter().map(|call| &call.metadata);
    let own = calls.filter(|call| call.enclosing_class_name.as_deref() == Some(class));
    let names = own.filter_map(|call| {
        let (object, name) = call.function_name.split_once('.')?;
        (matches!(object, "self" | "cls") && !name.contains('.')).then_some(name)
    });
    names.collect()
}

fn id_of<'a>((file, class): Class<'a>) -> ClassId<'a> {
    (std::ptr::from_ref(file), class)
}

fn declared<'a>((file, class): Class<'a>) -> &'a DeclaredClass {
    &file.declared_types.classes[class]
}

/// Text for `class` that no other class has.
pub(super) fn class_text((file, class): Class<'_>) -> Expr {
    Expr::Literal(format!("{}#{class}", file.file_path))
}

/// Does the class of an object of `class` say which method runs?
pub(super) fn has_replaced(class: Class<'_>) -> bool {
    !declared(class).replaced.is_empty()
}

/// Is `expr` a call that is bound to what it runs?
pub(super) fn is_bound(expr: &Expr) -> bool {
    let is_key =
        |name: &str| name.starts_with(KEY) || [ON_CLASS_CALL, OF_CLASS_CALL].contains(&name);
    matches!(expr, Expr::Call { name, .. } if is_key(name))
}

impl<'a> Names<'a> {
    /// What `self.name()` runs for the objects of `class` and of each subclass, if one of them
    /// replaces it. Without the classes whose method is abstract.
    pub fn replacements(
        &self,
        class: Class<'a>,
        name: &str,
        files: &'a [TypedFileRecord],
    ) -> Vec<(Class<'a>, Option<Helper<'a>>)> {
        let own = declared(class);
        if !own.is_extended || !own.replaced.contains(name) {
            return vec![];
        }
        let subclasses = self.subclasses(class, files);
        let classes = [class].into_iter().chain(subclasses.iter().copied());
        let inherited = |own| {
            let mut helper = self.method(class, name)?;
            helper.class = Some(own);
            Some(helper)
        };
        let runs = classes.map(|own| {
            let method = self.method(own, name);
            let is_inherited = self.is_inherited(own, class, name);
            (
                own,
                method.or_else(|| inherited(own).filter(|_| is_inherited)),
            )
        });
        runs.filter(|(class, _)| !self.is_abstract(*class, name))
            .collect()
    }

    /// Can there be an object of `class`: has it each method that a subclass replaces?
    pub fn is_complete(&self, class: Class<'a>) -> bool {
        // An empty method that gives no value in a subclass either is a hook.
        let gives_value = |name: &str| {
            let subclasses = self.subclasses(class, self.files);
            subclasses.iter().any(|class| {
                let method = self.method_of(*class, name);
                let method = method.is_some_and(|(_, m)| !returns(&m.ast.statements).is_empty());
                method || self.property_of(*class, name).is_some()
            })
        };
        let mut replaced = declared(class).replaced.iter();
        replaced.all(|name| match self.nearest(class, name) {
            Some((_, nearest)) => match nearest.abstract_methods.get(name) {
                Some(is_said) => !is_said && !gives_value(name),
                None => true,
            },
            None => false,
        })
    }

    fn is_abstract(&self, class: Class<'a>, name: &str) -> bool {
        let nearest = self.nearest(class, name);
        nearest.is_some_and(|(_, class)| class.abstract_methods.contains_key(name))
    }

    /// Does no known class between `class` and `base` have an own `name`? With a base that is not
    /// known, `class` probably has that of `base`.
    fn is_inherited(&self, class: Class<'a>, base: Class<'a>, name: &str) -> bool {
        let declaring = |class| {
            let nearest = self.nearest(class, name);
            nearest.map(|(_, class)| std::ptr::from_ref(class))
        };
        declaring(class) == declaring(base)
    }

    /// The first class with an own `name` for an object of `class`, and its file.
    fn nearest(
        &self,
        class: Class<'a>,
        name: &str,
    ) -> Option<(&'a TypedFileRecord, &'a DeclaredClass)> {
        let lineage = self.lineage(class).into_iter();
        let mut lineage = lineage.map(|class| (class.0, declared(class)));
        lineage.find(|(_, class)| class.methods.contains_key(name))
    }

    /// The method that a read of `name` runs on an object of `class`, with the file it is in.
    pub fn property_of(
        &self,
        class: Class<'a>,
        name: &str,
    ) -> Option<(&'a TypedFileRecord, &'a ParsedCallable)> {
        let (file, nearest) = self.nearest(class, name)?;
        let hash = nearest.properties.get(name)?;
        let mut callables = file.callables.iter();
        Some((file, callables.find(|c| c.metadata.hash == *hash)?))
    }
}
