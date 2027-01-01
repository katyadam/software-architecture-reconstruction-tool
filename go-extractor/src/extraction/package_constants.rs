//! Constants and variables that a Go file reads from the rest of its package or from an
//! imported one. The file is extracted again with their values, so that they count as if
//! it declared them itself (#180).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use models::ir::{language::Language, language_rules::ProjectFiles, project::TypedFileRecord};
use models::{Assignment, AssignmentKey, Import, Scope};
use rayon::prelude::*;
use statix::strings::is_number;
use tree_sitter::Node;

use super::{
    block_scopes::{declared, reads_outer},
    changed_variables, client_receivers, extract, import_suffix,
    imports::default_alias,
    module_imports::Packages,
    package_routers,
    shared::{PACKAGE_MEMBER, node_text, package_member, walk_named},
    source_form::references_binding,
    struct_types::PACKAGE_VARIABLES,
};

/// Name in the reading file -> declaration; `conf.Base` is stored as [`package_member`].
pub(super) type OuterNames = BTreeMap<String, Assignment>;

/// Cannot be imported; a generator script may sit in the directory of another package.
const MAIN: &str = "main";

/// Max files a constant may be built through.
const MAX_ROUNDS: usize = 8;

/// Go file, by its index in the project.
pub(super) struct Source {
    pub(super) index: usize,
    pub(super) text: String,
    pub(super) dir: PathBuf,
    pub(super) package: String,
    pub(super) is_test: bool,
    /// Qualifier (none for a dot import) and directory of each imported project package.
    pub(super) imports: Vec<(Option<String>, PathBuf)>,
}

/// Directory, package name, declared in `_test.go` files.
type PackageKey<'a> = (&'a Path, &'a str, bool);
/// Declared names; `None` for a name with two values, as under different build tags.
type Declared = BTreeMap<String, Option<Assignment>>;

pub(super) fn resolve(files: &mut [TypedFileRecord]) {
    let sources = sources(files);
    let words: Vec<HashSet<&str>> = sources.iter().map(|s| words(&s.text)).collect();
    let changed = changed_variables::find(files, &sources);
    let own_changed: Vec<OuterNames> = sources
        .iter()
        .map(|s| changed_variables::of_file(&files[s.index], s, &changed))
        .collect();
    let routers = package_routers::of_sources(files, &sources);
    let mut known = vec![OuterNames::new(); sources.len()];
    for _ in 0..MAX_ROUNDS {
        let packages = declarations(files, &sources, (&known, &routers), &changed);
        let updates: Vec<(usize, OuterNames, TypedFileRecord)> = sources
            .par_iter()
            .enumerate()
            .filter_map(|(at, source)| {
                let mut names = outer_names(source, &words[at], &packages, &known[at]);
                let file = &files[source.index];
                names.retain(|name, _| {
                    let own = declares(file, name) && !known[at].contains_key(name);
                    !own && !is_constructor_parameter(name, file)
                });
                names.extend(own_changed[at].clone());
                if names == known[at] {
                    return None;
                }
                // The text was extracted before, so it does not fail now.
                let record = extract(&source.text, &file.file_path, &names).ok()?;
                Some((at, names, record.into()))
            })
            .collect();
        if updates.is_empty() {
            break;
        }
        for (at, names, record) in updates {
            files[sources[at].index] = record;
            known[at] = names;
        }
    }
    client_receivers::resolve(files, &sources);
}

/// Takes the texts out of the records: nothing else needs them.
fn sources(files: &mut [TypedFileRecord]) -> Vec<Source> {
    let texts: Vec<String> = files
        .iter_mut()
        .map(|f| std::mem::take(&mut f.declared_types.source))
        .collect();
    let records: Vec<&TypedFileRecord> = files
        .iter()
        .filter(|f| f.language == Language::Go)
        .collect();
    let project = ProjectFiles::new(records.iter().map(|f| f.file_path.as_str()));
    let packages = Packages::new(&records, &project, |path| {
        std::fs::read_to_string(path).ok()
    });
    let dirs: BTreeSet<&Path> = records.iter().map(|f| directory(f)).collect();
    let go_files = files.iter().zip(texts).enumerate();
    go_files
        .filter(|(_, (file, _))| file.language == Language::Go)
        .map(|(index, (file, text))| Source {
            index,
            text,
            dir: directory(file).to_path_buf(),
            package: file.declared_types.package.clone(),
            is_test: file.file_path.ends_with("_test.go"),
            imports: file
                .imports
                .iter()
                .filter_map(|i| {
                    let (import, path) = (i.orig_module.as_str(), file.file_path.as_str());
                    let dir = match packages.is_path_of(import, path) {
                        Some(_) => packages.dir_of(import, path)?,
                        None => import_suffix::dir_of(import, directory(file), &dirs)?,
                    };
                    let qualifier = (i.orig_name != "*").then(|| qualifier(i, &dir, &records));
                    Some((qualifier, dir))
                })
                .collect(),
        })
        .collect()
}

/// Name of an imported package in the importing file: the alias, else the name the package
/// declares, which may differ from its directory.
fn qualifier(import: &Import, dir: &Path, files: &[&TypedFileRecord]) -> String {
    let codeword = &import.codeword;
    let mut declared = files
        .iter()
        .filter(|f| directory(f) == dir && !f.file_path.ends_with("_test.go"))
        .map(|f| &f.declared_types.package)
        .filter(|name| !name.is_empty() && *name != MAIN);
    let is_alias = codeword != default_alias(&import.orig_module);
    if is_alias || declared.clone().any(|name| name == codeword) {
        return codeword.clone();
    }
    declared.next().unwrap_or(codeword).clone()
}

fn directory(file: &TypedFileRecord) -> &Path {
    Path::new(&file.file_path).parent().unwrap_or(Path::new(""))
}

/// Names in `text`, and the package members it may read (`conf.Base` of `conf.Base.Path`).
fn words(text: &str) -> HashSet<&str> {
    let mut words = HashSet::new();
    for token in text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')) {
        let mut dots = token.match_indices('.').map(|(at, _)| at);
        let first = dots.next().unwrap_or(token.len());
        let second = dots.next().unwrap_or(token.len());
        words.extend([&token[..first], &token[..second], &token[first..second]]);
    }
    words
}

fn declarations<'a>(
    files: &[TypedFileRecord],
    sources: &'a [Source],
    (known, routers): (&[OuterNames], &[OuterNames]),
    changed: &HashSet<(PathBuf, String)>,
) -> BTreeMap<PackageKey<'a>, Declared> {
    let mut packages: BTreeMap<PackageKey, Declared> = BTreeMap::new();
    for ((source, outer), routers) in sources.iter().zip(known).zip(routers) {
        let file = &files[source.index];
        let variables = file.declared_types.constants.get(PACKAGE_VARIABLES);
        let key = (
            source.dir.as_path(),
            source.package.as_str(),
            source.is_test,
        );
        let declared = packages.entry(key).or_default();
        for (key, router) in routers {
            declared.insert(key.clone(), Some(router.clone()));
        }
        for (key, assignment) in &file.assignments {
            let name = &key.variable_name;
            // `cfg.URL = x` may run or not, and another file may have its own `cfg`.
            if key.scope != Scope::Global || outer.contains_key(name) || name.contains('.') {
                continue;
            }
            let value = is_text(assignment).then_some(assignment);
            if variables.is_some_and(|v| v.contains_key(name))
                && changed.contains(&(source.dir.clone(), name.clone()))
            {
                continue;
            }
            declared
                .entry(name.clone())
                .and_modify(|other| {
                    if other.as_ref() != value {
                        *other = None;
                    }
                })
                .or_insert_with(|| value.cloned());
        }
    }
    packages
}

/// A string or number, a URL or address with unknown parts, or the name of an environment variable.
/// Other expressions mean something only in the file that contains them.
pub(super) fn is_text(assignment: &Assignment) -> bool {
    is_text_value(&assignment.value, assignment.literal)
}

pub(super) fn is_text_value(value: &str, is_literal: bool) -> bool {
    let expression = |c: char| c.is_whitespace() || "()[]{}&".contains(c);
    let setting = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
    is_literal
        || is_number(value)
        || (value.contains([':', '/']) && !value.contains(expression) && !has_member(value))
        || (!value.is_empty() && value.chars().all(setting))
        || is_url_table(value) && names_in(value).next().is_none()
}

/// Is `value`, in source form, a list or a map?
pub(super) fn is_table(value: &str) -> bool {
    value.starts_with('[') || value.starts_with("map[")
}

/// A list or a map with a url or path in it.
pub(super) fn is_url_table(value: &str) -> bool {
    let mut texts = value.split(['"', '`']).skip(1).step_by(2);
    is_table(value) && texts.any(|text| text.contains("://") || text.starts_with('/'))
}

/// The names, also `cfg.Base`, in the elements of the list or map `value`.
pub(super) fn names_in(value: &str) -> impl Iterator<Item = &str> {
    let elements = value.split_once(['{', '}']).map_or("", |(_, rest)| rest);
    let between = elements.split(['"', '`']).step_by(2);
    let words =
        between.flat_map(|text| text.split(|c: char| !c.is_alphanumeric() && !"_.".contains(c)));
    words.filter(|word| word.contains(char::is_alphabetic))
}

/// `http://settings.Host`: the reading file may have another `Host`.
fn has_member(value: &str) -> bool {
    let mut parts = value.split('.').skip(1);
    parts.any(|part| part.starts_with(char::is_uppercase))
}

/// What the words of `source` name outside the file.
fn outer_names(
    source: &Source,
    words: &HashSet<&str>,
    packages: &BTreeMap<PackageKey, Declared>,
    known: &OuterNames,
) -> OuterNames {
    let mut names = HashMap::new();
    // The routers that the groups found so far are made from.
    let parents = known.values().filter_map(|a| a.value.split_once(".Group("));
    let parents: Vec<_> = parents.map(|(parent, _)| parent).collect();
    let mut add = |name: String, key: String, value: &Option<Assignment>| {
        if words.contains(name.as_str()) || parents.contains(&name.as_str()) {
            let kept = names.entry(key).or_insert_with(|| value.clone());
            if kept != value {
                *kept = None;
            }
        }
    };
    for (alias, dir) in &source.imports {
        let of_dir = packages
            .iter()
            .filter(|((d, package, test), _)| d == dir && *package != MAIN && !test)
            .flat_map(|(_, declared)| declared);
        for (name, value) in of_dir.filter(|(name, _)| name.starts_with(char::is_uppercase)) {
            // A list would replace its name in other texts.
            let value = &value.clone().filter(|a| !is_table(&a.value));
            match alias {
                Some(alias) => {
                    let name = format!("{alias}.{name}");
                    let key = package_member(&name);
                    add(name, key, value);
                }
                None => add(name.clone(), name.clone(), value),
            }
        }
    }
    for test in [false, true]
        .into_iter()
        .filter(|test| !test || source.is_test)
    {
        let key = (source.dir.as_path(), source.package.as_str(), test);
        for (key, value) in packages.get(&key).into_iter().flatten() {
            let name = key.trim_start_matches(PACKAGE_MEMBER);
            add(name.to_string(), key.clone(), value);
        }
    }
    let known = names.into_iter();
    known.filter_map(|(k, v)| Some((k, v?))).collect()
}

fn declares(file: &TypedFileRecord, name: &str) -> bool {
    file.assignments.contains_key(&AssignmentKey {
        scope: Scope::Global,
        variable_name: name.to_string(),
    })
}

/// `func NewClient(baseURL string)`: receiver fields are evaluated without the arguments
/// of the constructor, so its parameter would read as the constant.
// ponytail: the other functions of the file lose the constant too.
fn is_constructor_parameter(name: &str, file: &TypedFileRecord) -> bool {
    let name = name.trim_start_matches(PACKAGE_MEMBER);
    let name = name.split('.').next().unwrap_or(name);
    let callables = file.callables.iter().map(|c| &c.metadata);
    callables
        .filter(|c| c.name.to_ascii_lowercase().starts_with("new"))
        .any(|c| c.parameters.iter().any(|p| p.name == name))
}

/// Names that hide an outer name or package and whose value no assignment tells:
/// parameters, also of closures, and variables declared without a value of their own.
// ponytail: such a name hides the outer one in the whole function, not only in its block. A text
// of the file itself stays known if the function reads it outside of that block.
pub(super) fn hidden_names(
    function: Node,
    code: &str,
    outer: &OuterNames,
    own: &HashSet<String>,
) -> Vec<String> {
    let mut hidden = Vec::new();
    if outer.is_empty() && own.is_empty() {
        return hidden;
    }
    walk_named(function, &mut |node| {
        for (name, value) in declared(node) {
            let name = node_text(name, code);
            // `n, base := parse()`, `base := base + "/v1"`
            let is_unknown = value.is_none_or(|value| references_binding(value, code, name));
            let is_own = || own.contains(name) && !reads_outer(function, code, name);
            if is_unknown && (hides(outer, name) || is_own()) {
                hidden.push(name.to_string());
            }
        }
    });
    hidden
}

/// The names to which the file itself gives a text.
pub(super) fn own_texts(assignments: &HashMap<AssignmentKey, Assignment>) -> HashSet<String> {
    let own = assignments.iter();
    let own = own.filter(|(key, a)| key.scope == Scope::Global && is_text(a));
    own.map(|(key, _)| key.variable_name.clone()).collect()
}

/// Is `name` in `outer`, or a package that has members there?
pub(super) fn hides(outer: &OuterNames, name: &str) -> bool {
    let member = package_member(&format!("{name}."));
    outer.keys().any(|o| o == name || o.starts_with(&member))
}

/// A binding of `name` to itself: evaluation keeps the name.
pub(super) fn unknown_value(scope: &Scope, name: &str) -> (AssignmentKey, Assignment) {
    let key = AssignmentKey {
        scope: scope.clone(),
        variable_name: name.to_string(),
    };
    let assignment = Assignment {
        variable_name: name.to_string(),
        variable_type: String::new(),
        value: name.to_string(),
        literal: false,
    };
    (key, assignment)
}
