//! The constants that a type has, also through its superclasses and interfaces.

use models::ir::language_rules::{ConstantName, same_dir};
use models::ir::project::TypedFileRecord;
use statix::import_graph::shared_components;

use crate::extraction::calls::targets::Type;
use crate::extraction::constants::can_change;
use crate::extraction::type_names::{explicit_import, in_package, own_type, wildcard_candidates};

/// Max supertypes followed one after another; copies of a class can extend each other.
const MAX_SUPERTYPES: usize = 16;

/// A constant to look up.
#[derive(Clone, Copy)]
pub(super) struct Constant<'a, 'n> {
    name: &'n str,
    files: &'a [TypedFileRecord],
    supertypes_left: usize,
}

impl<'a, 'n> Constant<'a, 'n> {
    pub fn new(name: &'n str, files: &'a [TypedFileRecord]) -> Self {
        Self {
            name,
            files,
            supertypes_left: MAX_SUPERTYPES,
        }
    }

    /// In the type written `owner` in `file`. `None` if it has no such constant.
    pub fn in_written(&self, owner: &str, file: &'a TypedFileRecord) -> Option<ConstantName<'a>> {
        self.in_copies(&self.written(owner, file), None)
    }

    /// In the type with the fully qualified name `owner`, as `importer` sees it.
    pub fn in_qualified(
        &self,
        owner: &str,
        importer: &TypedFileRecord,
    ) -> Option<ConstantName<'a>> {
        self.in_copies(&self.nearest(owner, importer), None)
    }

    /// In the type `path` of `file`, its own or an inherited one; undeclared if its value is not
    /// known. `heir`: package of the subclass that asks, which does not inherit each constant.
    pub fn in_type(
        &self,
        file: &'a TypedFileRecord,
        path: &str,
        heir: Option<&str>,
    ) -> Option<ConstantName<'a>> {
        let types = &file.declared_types;
        let (class, constants) = types.constants.get_key_value(path)?;
        let field = format!("{path}.{}", self.name);
        let value = constants.get(self.name);
        if value.is_none() && !types.assigned.contains(&field) {
            return self.inherited(file, path);
        }
        let is_private = types.uninherited.get(&field);
        let is_hidden = |heir| is_private.is_some_and(|p| *p || types.package != heir);
        if heir.is_some_and(is_hidden) {
            return None;
        }
        // A subclass can set a field.
        let value =
            value.filter(|_| heir.is_none() || !can_change(self.name, path, file, self.files));
        Some(
            value.map_or(ConstantName::Undeclared, |value| ConstantName::Declared {
                file: &file.file_path,
                class,
                value,
            }),
        )
    }

    /// In the supertypes of the type `path` of `file`; undeclared if several give one.
    fn inherited(&self, file: &'a TypedFileRecord, path: &str) -> Option<ConstantName<'a>> {
        let above = Self {
            supertypes_left: self.supertypes_left.checked_sub(1)?,
            ..*self
        };
        let types = &file.declared_types;
        let written = types.supertypes.get(path)?.iter();
        let mut found = written.filter_map(|name| {
            let around = path.rsplit_once('.').map_or("", |(around, _)| around);
            let own = own_type(types, name, around);
            let copies = above.written(own.as_deref().unwrap_or(name), file);
            above.in_copies(&copies, Some(&types.package))
        });
        let first = found.next()?;
        let agree = found.all(|other| other == first);
        Some(if agree {
            first
        } else {
            ConstantName::Undeclared
        })
    }

    /// Copies of a type that disagree leave the constant undeclared.
    fn in_copies(&self, copies: &[Type<'a>], heir: Option<&str>) -> Option<ConstantName<'a>> {
        let mut found = copies
            .iter()
            .map(|(file, path)| self.in_type(file, path, heir));
        let value = |found: &Option<ConstantName<'a>>| match found {
            Some(ConstantName::Declared { value, .. }) => Some(*value),
            _ => None,
        };
        let first = found.next()?;
        let agree = found.all(|other| value(&other) == value(&first));
        if agree {
            first
        } else {
            Some(ConstantName::Undeclared)
        }
    }

    /// The type written `owner` in `file`, with its equally near copies.
    fn written(&self, owner: &str, file: &'a TypedFileRecord) -> Vec<Type<'a>> {
        let types = &file.declared_types;
        if let Some((path, _)) = types.constants.get_key_value(owner) {
            return vec![(file, path)];
        }
        if let Some(imported) = explicit_import(owner, &file.imports) {
            return self.nearest(&imported, file);
        }
        std::iter::once(in_package(&types.package, owner))
            .chain(wildcard_candidates(owner, &file.imports))
            .map(|name| self.nearest(&name, file))
            .find(|copies| !copies.is_empty())
            .unwrap_or_default()
    }

    /// The declarations of a fully qualified type that are nearest to `importer`.
    // ponytail: scans all files per name; index by package if constant-heavy projects get slow.
    fn nearest(&self, qualified: &str, importer: &TypedFileRecord) -> Vec<Type<'a>> {
        let shared = |f: &TypedFileRecord| shared_components(&f.file_path, &importer.file_path);
        let files = self.files.iter();
        let mut copies: Vec<Type> = files
            .filter_map(|f| Some((f, type_in(f, qualified, importer)?)))
            .collect();
        let nearest = copies.iter().map(|(f, _)| shared(f)).max();
        copies.retain(|(f, _)| Some(shared(f)) == nearest);
        copies
    }
}

/// Path of the type `qualified` names in `file`. The default package is one directory.
fn type_in<'a>(
    file: &'a TypedFileRecord,
    qualified: &str,
    importer: &TypedFileRecord,
) -> Option<&'a str> {
    let types = &file.declared_types;
    if types.package.is_empty() && !same_dir(&file.file_path, &importer.file_path) {
        return None;
    }
    let (path, _) = types.constants.get_key_value(types.path_of(qualified)?)?;
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::{constants::declaration, extract_syntactic};

    const PATHS: &str = r#"public class Paths { public static final String P = "/items"; }"#;
    const OTHER: &str = r#"interface Other { String P = "/other"; }"#;

    /// Value of `name`, written in the class `User` or outside of it, with `User` in the package `p`
    /// and each other type in `k`.
    fn value(name: &str, class: Option<&str>, user: &str, others: &[&str]) -> Option<String> {
        let user = format!("package p;\n{user}");
        let mut files: Vec<TypedFileRecord> =
            vec![extract_syntactic(&user, "s/p/User.java").unwrap().into()];
        for (i, code) in others.iter().enumerate() {
            let code = format!("package k;\n{code}");
            let path = format!("s/k/{i}.java");
            files.push(extract_syntactic(&code, &path).unwrap().into());
        }
        match declaration(name, class, &files[0], &files) {
            ConstantName::Declared { value, .. } => Some(value.to_string()),
            _ => None,
        }
    }

    #[test]
    fn found_through_supertypes_in_javas_order() {
        let child = "class Child extends Paths { }";
        let own = r#"class Child extends Paths { static final String P = "/own"; }"#;
        let private = r#"class Hidden { private static final String P = "/x"; }"#;
        let user = "import k.*; class User { }";
        for (name, user, others, expected) in [
            ("Child.P", user, vec![PATHS, child], "/items"),
            ("Child.P", user, vec![PATHS, own], "/own"),
            (
                "Child.P",
                user,
                vec![OTHER, "enum Child implements Other { ONE }"],
                "/other",
            ),
            (
                "Child.P",
                user,
                vec![
                    OTHER,
                    private,
                    "class Child extends Hidden implements Other { }",
                ],
                "/other",
            ),
            (
                "P",
                "import k.*; class User extends Paths { }",
                vec![PATHS],
                "/items",
            ),
            (
                "P",
                "import static k.Child.P; class User { }",
                vec![PATHS, child],
                "/items",
            ),
            (
                "P",
                "import static k.Child.*; class User { }",
                vec![PATHS, child],
                "/items",
            ),
            // The inner class inherits it, which hides that of the outer one.
            (
                "P",
                r#"import k.*; class Out { static final String P = "/out"; static class User extends Paths { } }"#,
                vec![PATHS],
                "/items",
            ),
        ] {
            let class = if user.contains("Out") {
                "Out.User"
            } else {
                "User"
            };
            let got = value(name, Some(class), user, &others);
            assert_eq!(
                got,
                Some(format!("\"{expected}\"")),
                "{name} {user} {others:?}"
            );
        }
    }

    #[test]
    fn unclear_constant_is_undeclared() {
        let open = "class Child extends Paths { static final String P; static { P = f(); } }";
        for others in [
            vec![
                PATHS,
                OTHER,
                "class Child extends Paths implements Other { }",
            ],
            vec![PATHS, open],
            vec![PATHS, "class Child extends lib.Paths { }"],
            vec![
                "class Paths { static String P = \"/x\"; }",
                "class Child extends Paths { void f() { P = f(); } }",
            ],
            vec![
                "class Paths { private static final String P = \"/x\"; }",
                "class Child extends Paths { }",
            ],
            vec![
                "class Paths extends Child { }",
                "class Child extends Paths { }",
            ],
            // Only the package `p` sees that of `User`.
            vec!["class Child extends p.User { }"],
        ] {
            let user = r#"import k.*; class User { static final String P = "/x"; }"#;
            assert_eq!(value("Child.P", None, user, &others), None, "{others:?}");
        }
    }
}
