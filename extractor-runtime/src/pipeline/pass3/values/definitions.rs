//! Whether a text is a value or source code, and which declaration a name reads (#173).

use std::collections::{HashMap, HashSet};

use models::{
    Assignment, AssignmentKey, Import, MessageEdge, Scope,
    ir::project::{ImportKind, ProjectIR, TypedFileRecord},
};
use statix::strings::unquote;

use crate::language_rules::rules;

/// Opens a hole in an f-string.
const HOLE: char = '{';

/// Max lookups on the way to a literal; bounds names that refer to each other.
pub(crate) const MAX_STEPS: usize = 16;

/// Declared values that are expressions, not literals, as the environments store them:
/// both kinds are plain text there.
pub(crate) struct SourceTexts(HashMap<String, HashSet<String>>);

impl SourceTexts {
    pub fn of(project_ir: &ProjectIR) -> Self {
        let mut texts: HashMap<String, HashSet<String>> = HashMap::new();
        for file in &project_ir.files {
            let assigned = file
                .assignments
                .iter()
                .filter(|(key, a)| !matches!(key.scope, Scope::Function(_)) && !a.literal)
                .map(|(key, assignment)| (&key.variable_name, assignment.value.as_str()));
            let fields = file.entities.iter().flat_map(|e| &e.fields);
            let initial = fields.filter_map(|f| Some((&f.name, f.initial_value.as_deref()?)));
            for (name, value) in assigned.chain(initial) {
                let value = value.trim();
                if !is_value(value) {
                    let names = texts.entry(stored(value).to_string()).or_default();
                    names.insert(name.to_lowercase());
                }
            }
        }
        Self(texts)
    }

    /// Whether `text`, the value of `name` in `file`, is such an expression or contains a
    /// call out of one. It is not if the declaration that `name` reads is that literal.
    /// A single word may also be a literal, so it counts for its own name only.
    pub fn contain(
        &self,
        name: &str,
        text: &str,
        file: &TypedFileRecord,
        project_ir: &ProjectIR,
    ) -> bool {
        if declared_literal(name, file, project_ir, MAX_STEPS) == Some(text) {
            return false;
        }
        if has_hole(text) && declaration(name, file, project_ir, MAX_STEPS).is_some() {
            return true;
        }
        let name = name.rsplit('.').next().unwrap_or(name).to_lowercase();
        let word = text.chars().all(|c| c.is_alphanumeric() || c == '_');
        let whole = self.0.get(text);
        whole.is_some_and(|names| !word || names.contains(&name))
            || self
                .0
                .keys()
                .any(|source| source.contains('(') && text.contains(source.as_str()))
    }
}

/// The literal that `name` stands for in `file`, also through other names.
fn declared_literal<'a>(
    name: &str,
    file: &'a TypedFileRecord,
    project_ir: &'a ProjectIR,
    steps: usize,
) -> Option<&'a str> {
    let steps = steps.checked_sub(1)?;
    let (assignment, source) = declaration(name, file, project_ir, steps)?;
    let value = assignment.value.trim();
    match unquote(value) {
        Some(literal) => Some(literal),
        None if assignment.literal => Some(value),
        None => declared_literal(value, source, project_ir, steps),
    }
}

/// The declaration that `name` reads in `file`, with its file: the module's own, else the
/// imported one, else the project constant with the name's last part.
pub(crate) fn declaration<'a>(
    name: &str,
    file: &'a TypedFileRecord,
    project_ir: &'a ProjectIR,
    steps: usize,
) -> Option<(&'a Assignment, &'a TypedFileRecord)> {
    let steps = steps.checked_sub(1)?;
    let file_at = |path: &str| project_ir.files.iter().find(|f| f.file_path == path);
    if let Some(own) = global(file, name) {
        return Some((own, file));
    }
    if import_of(name, file).is_some() {
        // Else declared outside the project.
        let definition = imported(name, file, project_ir)?;
        let (path, member) = definition.split_once('#')?;
        return declaration(member, file_at(path)?, project_ir, steps);
    }
    if let Some((object, attribute)) = name.split_once('.')
        && let Some(instance) = global(file, object)
    {
        let (class, _) = instance.value.split_once('(')?;
        return declaration(&format!("{class}.{attribute}"), file, project_ir, steps);
    }
    // Class attributes are stored under their bare name.
    let last = name.rsplit('.').next()?;
    let constant = || file_at(&project_ir.constants.get(last)?.source_file);
    let source = global(file, last).map(|_| file).or_else(constant)?;
    Some((global(source, last)?, source))
}

fn global<'a>(file: &'a TypedFileRecord, name: &str) -> Option<&'a Assignment> {
    file.assignments.get(&AssignmentKey {
        scope: Scope::Global,
        variable_name: name.to_string(),
    })
}

/// `value` without outer quotes; an f-string with holes also without its prefix.
fn stored(value: &str) -> &str {
    let body = value.trim_start_matches(['f', 'F', 'r', 'R']);
    let value = match body.starts_with(['"', '\'']) && body.contains(HOLE) {
        true => body,
        false => value,
    };
    value.trim_matches(['"', '\''])
}

/// Whether an evaluated text has an unknown part. `${` and `#{` open placeholders, which
/// have their own step.
fn has_hole(text: &str) -> bool {
    text.match_indices(HOLE)
        .any(|(at, _)| !text[..at].ends_with(['$', '#']))
}

/// Literal default of the initializer parameter `name`, if all initializers agree.
pub(crate) fn initializer_default(name: &str, file: &TypedFileRecord) -> Option<String> {
    let mut defaults = file
        .callables
        .iter()
        .filter(|c| {
            c.metadata
                .name
                .starts_with(crate::pipeline::pass3::messages::edges::INITIALIZER_FUNCTION_PREFIX)
        })
        .flat_map(|c| &c.metadata.parameters)
        .filter(|p| p.name == name)
        .map(|p| unquote(p.initial_value.as_deref()?));
    let first = defaults.next()??;
    defaults
        .all(|other| other == Some(first))
        .then(|| first.to_string())
}

/// Whether the function of `edge` itself declares the first word of `name`, or of an
/// operand if it is a concatenation.
pub(crate) fn is_local(name: &str, edge: &MessageEdge, file: &TypedFileRecord) -> bool {
    let roots: Vec<&str> = name
        .split('+')
        .filter_map(|operand| operand.trim().split('.').next())
        .collect();
    let assigned = |key: &AssignmentKey| {
        roots.contains(&key.variable_name.as_str())
            && matches!(&key.scope, Scope::Function(name) if *name == edge.function_name)
    };
    let bound = file.declared_types.bound.get(&edge.function_hash);
    file.assignments.keys().any(assigned)
        || bound.is_some_and(|names| roots.iter().any(|root| names.contains(*root)))
        || file.callables.iter().any(|c| {
            c.metadata.hash == edge.function_hash
                && c.metadata
                    .parameters
                    .iter()
                    .any(|p| roots.contains(&p.name.as_str()))
        })
}

fn is_value(source: &str) -> bool {
    source.is_empty()
        || unquote(source).is_some()
        || source.parse::<f64>().is_ok()
        || source.parse::<bool>().is_ok()
}

/// The project declaration that `name` reads in the function of `edge`; equal for two files only if both read
/// the same one. `None` for expressions and for names declared outside the project.
pub(crate) fn definition(
    name: &str,
    edge: &MessageEdge,
    file: &TypedFileRecord,
    project_ir: &ProjectIR,
) -> Option<String> {
    let identifier =
        |part: &str| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_');
    if is_local(name, edge, file) || !name.split('.').all(identifier) {
        return None;
    }
    rules(file.language)
        .definition(name, file, &project_ir.files)
        .or_else(|| imported(name, file, project_ir))
}

/// Whether the module `file` itself binds the first word of `name`, also by an import.
pub(crate) fn declares(name: &str, file: &TypedFileRecord) -> bool {
    let root = name.split('.').next().unwrap_or(name);
    global(file, root).is_some() || import_of(name, file).is_some()
}

/// The import that `name` starts with, and the rest of `name`.
fn import_of<'a, 'n>(name: &'n str, file: &'a TypedFileRecord) -> Option<(&'a Import, &'n str)> {
    file.imports.iter().find_map(|import| {
        let member = name.strip_prefix(import.codeword.as_str())?;
        (member.is_empty() || member.starts_with('.')).then_some((import, member))
    })
}

/// `name` through the import graph, else as a module-level name of `file` itself.
fn imported(name: &str, file: &TypedFileRecord, project_ir: &ProjectIR) -> Option<String> {
    let root = name.split('.').next()?;
    let Some((import, member)) = import_of(name, file) else {
        let mut keys = file.assignments.keys();
        let own = keys.any(|key| key.variable_name == root && key.scope == Scope::Global);
        return own.then(|| format!("{}#{name}", file.file_path));
    };
    let target = project_ir
        .import_graph
        .lookup(&file.file_path, &import.codeword)?;
    let path = match target.kind {
        ImportKind::Module => member.trim_start_matches('.').to_string(),
        _ => format!("{}{member}", target.fully_qualified_name),
    };
    (!path.is_empty()).then(|| format!("{}#{path}", target.source_file))
}
