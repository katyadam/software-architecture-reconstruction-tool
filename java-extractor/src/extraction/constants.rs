//! Which constant a Java name denotes.

use std::collections::BTreeSet;

use models::ir::language::Language;
use models::ir::language_rules::{ConstantName, same_dir};
use models::ir::project::TypedFileRecord;
use models::ir::syntax::DeclaredTypes;
use statix::import_graph::shared_components;
use statix::strings::{concat_text, parenthesized, split_concat};

use crate::extraction::calls::http_methods;
use crate::extraction::type_imports::{TypeIndex, resolve};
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

/// Text of the constant or field `name`, see [`declaration`]; `None` unless all it is built from
/// is known and nothing can change it. All of `HttpMethod.GET` is its own source, a part of a text
/// is not known. `method`: hash of the method the name is written in.
pub fn text<'a>(
    name: &str,
    class: &str,
    method: &str,
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
    index: &TypeIndex<'a>,
) -> Option<String> {
    let scopes = [method, class];
    let text = text_within(name, &scopes, file, files, index, &mut 0)?;
    let is_text = !text.contains("HttpMethod.") || http_methods::named_in(&text).is_some();
    is_text.then_some(text)
}

/// `scopes`: what the name is written in, see [`is_hidden`]; the last one is a type.
fn text_within<'a>(
    name: &str,
    scopes: &[&str],
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
    index: &TypeIndex<'a>,
    read: &mut usize,
) -> Option<String> {
    if http_methods::named_in(name).is_some() {
        return Some(name.to_string());
    }
    *read += 1;
    if *read > MAX_DECLARATIONS {
        return None;
    }
    let ConstantName::Declared {
        file: declaring,
        class,
        value,
    } = declaration(name, scopes.last().copied(), file, files)
    else {
        return None;
    };
    let owner = (declaring, class);
    let declaring = files.iter().find(|f| f.file_path == declaring)?;
    let field = name.rsplit('.').next()?;
    if is_hidden(name, scopes, owner, file, index) || can_change(field, class, declaring, files) {
        return None;
    }
    concat_text(value, &mut |name| {
        text_within(name, &[class], declaring, files, index, read)
    })
}

/// Whether a scope nearer than the type `owner` (file, path) has another field written `name`:
/// its own without a known value, or an inherited one. A scope is a type, with those around it,
/// or the hash of a method, which stands for the anonymous classes around the method.
fn is_hidden<'a>(
    name: &str,
    scopes: &[&str],
    owner: (&str, &str),
    file: &'a TypedFileRecord,
    index: &TypeIndex<'a>,
) -> bool {
    let assigned = &file.declared_types.assigned;
    let mut nearer = scopes
        .iter()
        .flat_map(|scope| enclosing(scope))
        .take_while(|path| *path != owner.1);
    nearer.any(|path| {
        assigned.contains(&format!("{path}.{name}")) || inherits(path, name, owner, file, index)
    })
}

/// Whether a supertype of `path`, or of an anonymous class around it, other than `owner` has a
/// field `name` that `path` inherits.
pub(super) fn inherits<'a>(
    path: &str,
    name: &str,
    owner: (&str, &str),
    file: &'a TypedFileRecord,
    index: &TypeIndex<'a>,
) -> bool {
    let package = &file.declared_types.package;
    let anonymous = file.declared_types.anonymous.get(path);
    let around = anonymous.into_iter().flatten();
    let mut pending: Vec<_> = around
        .flat_map(|written| types_named(written, path, file, index))
        .chain(supertypes(path, file, index))
        .collect();
    let mut seen = BTreeSet::new();
    while let Some((file, path)) = pending.pop() {
        let is_owner = (file.file_path.as_str(), path) == owner;
        if is_owner || !seen.insert((file.file_path.as_str(), path)) {
            continue;
        }
        let types = &file.declared_types;
        let field = format!("{path}.{name}");
        let has_value = types
            .constants
            .get(path)
            .is_some_and(|c| c.contains_key(name));
        let is_inherited = match types.uninherited.get(&field) {
            Some(is_private) => !is_private && types.package == *package,
            None => true,
        };
        if (has_value || types.assigned.contains(&field)) && is_inherited {
            return true;
        }
        pending.extend(supertypes(path, file, index));
    }
    false
}

pub(crate) fn supertypes<'a>(
    path: &str,
    file: &'a TypedFileRecord,
    index: &TypeIndex<'a>,
) -> Vec<(&'a TypedFileRecord, &'a str)> {
    let written = file.declared_types.supertypes.get(path);
    let written = written.into_iter().flatten();
    written
        .flat_map(|name| types_named(name, path, file, index))
        .collect()
}

/// The type written `name` in the scope `from`; every type of that simple name if it is unclear
/// which one that is, none if it is imported from outside the project.
fn types_named<'a>(
    name: &str,
    from: &str,
    file: &'a TypedFileRecord,
    index: &TypeIndex<'a>,
) -> Vec<(&'a TypedFileRecord, &'a str)> {
    let declared = |file: &'a TypedFileRecord, path: &str| {
        let (path, _) = file.declared_types.constants.get_key_value(path)?;
        Some((file, path.as_str()))
    };
    if let Some((declaring, path)) = resolve(name, file, index)
        && (declaring.file_path != file.file_path
            || own_type(&file.declared_types, name, from).as_ref() == Some(&path))
    {
        return declared(declaring, &path).into_iter().collect();
    }
    if explicit_import(name, &file.imports).is_some() {
        return Vec::new();
    }
    let simple = |path: &str| path.rsplit('.').next() == name.rsplit('.').next();
    let namesakes = index.iter().filter(|(qualified, _)| simple(qualified));
    namesakes
        .flat_map(|(qualified, files)| files.iter().map(move |f| (*f, qualified)))
        .filter_map(|(f, qualified)| declared(f, f.declared_types.path_of(qualified)?))
        .collect()
}

/// Whether the field `name` of type `owner` can hold another value than the declared one.
// ponytail: a field that is not private counts as changed if any Java file assigns a field of
// its name on another object; compare the object's type if real projects need it.
fn can_change(
    name: &str,
    owner: &str,
    declaring: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> bool {
    let path = format!("{owner}.{name}");
    let types = &declaring.declared_types;
    types.assigned.contains(&path)
        || types.exposed.contains(&path)
            && files
                .iter()
                .any(|f| f.language == Language::Java && f.declared_types.assigned.contains(name))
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
