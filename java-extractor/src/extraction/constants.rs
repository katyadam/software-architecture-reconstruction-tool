//! Which constant a Java name denotes.

use std::collections::BTreeSet;

use models::ir::language_rules::{ConstantName, same_dir};
use models::ir::project::TypedFileRecord;
use models::ir::syntax::DeclaredTypes;
use statix::import_graph::shared_components;
use statix::strings::{concat_text, parenthesized, split_concat};

use crate::extraction::type_names::{
    enclosing, explicit_import, in_package, own_type, wildcard_candidates,
};

/// `expr`, written in type `from`, with own-file constants spelled out: `BASE` -> `C.BASE`.
pub fn qualify(expr: &str, from: &str, types: &DeclaredTypes) -> String {
    let operands: Vec<String> = split_concat(expr)
        .into_iter()
        .map(|operand| match parenthesized(operand) {
            Some(inner) => format!("({})", qualify(inner, from, types)),
            None => own_constant(operand, from, types).unwrap_or(operand.to_string()),
        })
        .collect();
    operands.join(" + ")
}

fn own_constant(name: &str, from: &str, types: &DeclaredTypes) -> Option<String> {
    let (owner, constant) = match name.rsplit_once('.') {
        Some((owner, constant)) => (own_type(types, owner, from)?, constant),
        None => {
            let declares = |path: &&str| {
                types
                    .constants
                    .get(*path)
                    .is_some_and(|c| c.contains_key(name))
            };
            (enclosing(from).find(declares)?.to_string(), name)
        }
    };
    Some(format!("{owner}.{constant}"))
}

/// Declaration of `name` (`BASE`, `Paths.BASE`, `com.x.Paths.V1.BASE`) as `file` sees it.
/// `class`: path of the type the name is written in, if known.
// ponytail: an inherited constant stays undeclared; follow supertypes if real projects need it.
pub fn declaration<'a>(
    name: &str,
    class: Option<&str>,
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
) -> ConstantName<'a> {
    let own = class.and_then(|c| own_constant(name, c, &file.declared_types));
    let name = own.as_deref().unwrap_or(name);
    let found = match name.rsplit_once('.') {
        Some((owner, constant)) => of_type(owner, constant, file, files),
        None => statically_imported(name, file, files),
    };
    found.unwrap_or(ConstantName::Undeclared)
}

/// Max declarations read per constant; bounds constants that refer to each other.
const MAX_DECLARATIONS: usize = 64;

/// Text of the constant `name`, see [`declaration`]; `None` unless all it is built from is known.
pub fn text(
    name: &str,
    class: Option<&str>,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> Option<String> {
    text_within(name, class, file, files, &mut 0)
}

fn text_within(
    name: &str,
    class: Option<&str>,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
    read: &mut usize,
) -> Option<String> {
    *read += 1;
    if *read > MAX_DECLARATIONS {
        return None;
    }
    let ConstantName::Declared {
        file: declaring,
        class,
        value,
    } = declaration(name, class, file, files)
    else {
        return None;
    };
    let declaring = files.iter().find(|f| f.file_path == declaring)?;
    concat_text(value, &mut |name| {
        text_within(name, Some(class), declaring, files, read)
    })
}

fn statically_imported<'a>(
    name: &str,
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
) -> Option<ConstantName<'a>> {
    if let Some(imported) = explicit_import(name, &file.imports) {
        let (owner, constant) = imported.rsplit_once('.')?;
        return qualified(owner, constant, file, files);
    }
    // `import static com.x.Paths.*`: the wildcard's module is the type.
    let mut wildcards = file.imports.iter().filter(|i| i.orig_name == "*");
    wildcards.find_map(|i| {
        qualified(&i.orig_module, name, file, files).filter(|c| *c != ConstantName::Undeclared)
    })
}

/// `constant` of the type written as `owner` in `file`.
fn of_type<'a>(
    owner: &str,
    constant: &str,
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
) -> Option<ConstantName<'a>> {
    if file.declared_types.constants.contains_key(owner) {
        return in_type(file, owner, constant);
    }
    if let Some(imported) = explicit_import(owner, &file.imports) {
        return qualified(&imported, constant, file, files);
    }
    let sibling = in_package(&file.declared_types.package, owner);
    [sibling]
        .into_iter()
        .chain(wildcard_candidates(owner, &file.imports))
        .find_map(|name| qualified(&name, constant, file, files))
}

/// `constant` of a fully qualified type, from the file nearest to `importer`. Equally near
/// files that disagree leave it undeclared. `None` if no file declares the type.
// ponytail: scans all files per name; index by package if constant-heavy projects get slow.
fn qualified<'a>(
    owner: &str,
    constant: &str,
    importer: &TypedFileRecord,
    files: &'a [TypedFileRecord],
) -> Option<ConstantName<'a>> {
    let shared = |f: &TypedFileRecord| shared_components(&f.file_path, &importer.file_path);
    let declaring: Vec<(&TypedFileRecord, &str)> = files
        .iter()
        .filter_map(|f| Some((f, type_in(f, owner, importer)?)))
        .collect();
    let nearest = declaring.iter().map(|(f, _)| shared(f)).max()?;
    let mut found: Vec<ConstantName> = declaring
        .into_iter()
        .filter(|(f, _)| shared(f) == nearest)
        .map(|(f, path)| in_type(f, path, constant).unwrap_or(ConstantName::Undeclared))
        .collect();
    let values: BTreeSet<Option<&str>> = found
        .iter()
        .map(|c| match c {
            ConstantName::Declared { value, .. } => Some(*value),
            _ => None,
        })
        .collect();
    (values.len() == 1)
        .then(|| found.swap_remove(0))
        .or(Some(ConstantName::Undeclared))
}

/// Path of the type `qualified` names in `file`. The default package is one directory.
fn type_in<'n>(
    file: &TypedFileRecord,
    qualified: &'n str,
    importer: &TypedFileRecord,
) -> Option<&'n str> {
    let types = &file.declared_types;
    if types.package.is_empty() && !same_dir(&file.file_path, &importer.file_path) {
        return None;
    }
    types.path_of(qualified)
}

fn in_type<'a>(file: &'a TypedFileRecord, path: &str, constant: &str) -> Option<ConstantName<'a>> {
    let (class, constants) = file.declared_types.constants.get_key_value(path)?;
    Some(ConstantName::Declared {
        file: &file.file_path,
        class,
        value: constants.get(constant)?,
    })
}
