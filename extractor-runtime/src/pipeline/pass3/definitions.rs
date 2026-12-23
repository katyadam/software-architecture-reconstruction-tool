//! Whether a text is a value or source code, and which declaration a name reads (#173).

use std::collections::HashSet;

use models::{
    Scope,
    ir::project::{ImportKind, ProjectIR, TypedFileRecord},
};
use statix::strings::unquote;

use crate::language_rules::rules;

/// Declared values that are expressions, not literals, as the environments store them.
/// The environments hold both kinds as plain text.
pub(super) struct SourceTexts(HashSet<String>);

impl SourceTexts {
    pub fn of(project_ir: &ProjectIR) -> Self {
        let mut texts = HashSet::new();
        for file in &project_ir.files {
            let assigned = file
                .assignments
                .iter()
                .filter(|(key, a)| !matches!(key.scope, Scope::Function(_)) && !a.literal)
                .map(|(_, assignment)| assignment.value.as_str());
            let fields = file.entities.iter().flat_map(|e| &e.fields);
            let initial = fields.filter_map(|field| field.initial_value.as_deref());
            texts.extend(
                assigned
                    .chain(initial)
                    .map(str::trim)
                    .filter(|value| !is_value(value))
                    .map(|value| value.trim_matches(['"', '\'']).to_string()),
            );
        }
        Self(texts)
    }

    /// Whether `text` is such an expression or contains a call out of one.
    pub fn contain(&self, text: &str) -> bool {
        let inside = |source: &String| source.contains('(') && text.contains(source.as_str());
        self.0.contains(text) || self.0.iter().any(inside)
    }
}

fn is_value(source: &str) -> bool {
    source.is_empty()
        || unquote(source).is_some()
        || source.parse::<f64>().is_ok()
        || source.parse::<bool>().is_ok()
}

/// The project declaration `name` reads in `file`; equal for two files only if both read
/// the same one. `None` for expressions and for names declared outside the project.
pub(super) fn definition(
    name: &str,
    file: &TypedFileRecord,
    project_ir: &ProjectIR,
) -> Option<String> {
    let identifier =
        |part: &str| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_');
    if !name.split('.').all(identifier) {
        return None;
    }
    rules(file.language)
        .definition(name, file, &project_ir.files)
        .or_else(|| imported(name, file, project_ir))
}

/// `name` through the import graph, else as a module-level name of `file` itself.
fn imported(name: &str, file: &TypedFileRecord, project_ir: &ProjectIR) -> Option<String> {
    let root = name.split('.').next()?;
    let assigned = |in_scope: fn(&Scope) -> bool| {
        let mut keys = file.assignments.keys();
        keys.any(|key| key.variable_name == root && in_scope(&key.scope))
    };
    if assigned(|scope| matches!(scope, Scope::Function(_))) {
        return None;
    }
    let member = file.imports.iter().find_map(|import| {
        let member = name.strip_prefix(import.codeword.as_str())?;
        (member.is_empty() || member.starts_with('.')).then_some((import, member))
    });
    let Some((import, member)) = member else {
        let own = assigned(|scope| matches!(scope, Scope::Global));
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
