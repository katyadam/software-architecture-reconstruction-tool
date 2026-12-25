//! Pass-attr: resolves `var.field` attribute accesses to class-field defaults.
//!
//! For each global-scope binding `var = ClassName()`, resolves `ClassName` via the
//! `ImportGraph` to an `Entity`, then emits `"var.field_name" -> default_value` pairs
//! keyed by the importer file path. Pass 3 layers these below project constants and
//! CLI overrides so that `settings.cds_url` resolves without manual `constants.json`.

use std::collections::HashMap;

use env_scraper::ScopedEnv;
use models::{
    Entity, Scope,
    ir::project::{ImportKind, ProjectIR, TypedFileRecord},
};
use once_cell::sync::Lazy;
use regex::Regex;

use crate::pipeline::pass3::environment::{
    constants::SettingValues, env_lookups, settings_parameters::settings_parameters,
};

/// Dotted attribute key (`"settings.cds_url"`) -> stripped literal default.
type AttrMap = HashMap<String, String>;

/// Per-file attribute map: importer file path -> [`AttrMap`].
/// Importer file path basically means the file where the class object is instantiated at.
pub type PerFileAttrMap = HashMap<String, AttrMap>;

/// Temporary index built once per `resolve_all` call for O(1) file lookups.
type FileIndex<'a> = HashMap<&'a str, &'a TypedFileRecord>;

/// Finds a file by its path.
pub(super) type FileAt<'f, 'a> = &'f dyn Fn(&str) -> Option<&'a TypedFileRecord>;

/// Regex matching a bare constructor call at the start of an assignment value.
/// Captures the class name from expressions like `Settings()` or `MyClass( )`.
static CONSTRUCTOR_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^([A-Za-z_][A-Za-z0-9_]*)\s*\(").expect("valid regex literal"));

/// Intermediate result of Stage 1 — a global-scope instance binding.
struct Binding<'a> {
    /// Absolute path of the file containing the binding assignment.
    importer_file: &'a str,
    /// Variable name on the left-hand side (e.g. `"settings"`).
    var_name: &'a str,
    /// Class name used on the right-hand side (e.g. `"Settings"`).
    class_ref: String,
}

/// Resolve attribute defaults from class field declarations across the whole project.
///
/// For each global-scope assignment of the form `var = ClassName()` (or the
/// annotated form `var: ClassName = ClassName()`), this function:
///
/// 1. Collects candidate bindings (Stage 1).
/// 2. Resolves each binding's class reference to an `Entity` via `ImportGraph`
///    (Stage 2), falling back to a local entity lookup when no import is found.
/// 3. Emits `"var.field_name" -> literal_default` pairs for every field that
///    carries a non-empty literal default (Stage 3).
///
/// Returns a two-level map: outer key is the importer file path; inner key is
/// the dotted attribute path (e.g. `"settings.cds_url"`); value is the stripped
/// literal default.
pub fn resolve_all(
    project_ir: &ProjectIR,
    external_constants: &HashMap<String, String>,
) -> PerFileAttrMap {
    resolve_all_scoped(project_ir, external_constants, &ScopedEnv::default())
}

/// `resolve_all` with scraped env values, each read by the service that owns it.
///
/// `external_constants` holds the user's constants and the uncontested scraped
/// ones. A scraped name with several values is no project-wide constant: it goes
/// into each file's attributes instead, under its bare name. Environment lookups in
/// code are bound too, if `scraped` knows the deployment.
pub fn resolve_all_scoped(
    project_ir: &ProjectIR,
    external_constants: &HashMap<String, String>,
    scraped: &ScopedEnv,
) -> PerFileAttrMap {
    // Stage 1: collect candidate bindings from global-scope assignments.
    let bindings = collect_bindings(project_ir);

    // Index files by path once so Stage 2 lookups are O(1).
    let file_index: FileIndex<'_> = project_ir
        .files
        .iter()
        .map(|f| (f.file_path.as_str(), f))
        .collect();

    let file_at: FileAt = &|path| file_index.get(path).copied();

    // Stage 2+3: resolve each binding to an entity and emit dotted constants.
    let mut result = PerFileAttrMap::new();
    let of_variables = bindings.iter().filter_map(|binding| {
        let (file, class) = (binding.importer_file, &binding.class_ref);
        let entity = resolve_entity(file, class, project_ir, file_at)?;
        Some((file, binding.var_name, entity))
    });
    let of_parameters = project_ir.files.iter().flat_map(|file| {
        let parameters = settings_parameters(file, project_ir, file_at).into_iter();
        parameters.map(|(name, entity)| (file.file_path.as_str(), name, entity))
    });

    for (file, name, entity) in of_variables.chain(of_parameters) {
        let bucket = result.entry(file.to_string()).or_default();
        let settings = SettingValues::of(file, external_constants, scraped);
        emit_field_defaults(name, entity, bucket, &settings);
    }

    for file in &project_ir.files {
        let contested = scraped.contested_for(&file.file_path);
        if !contested.is_empty() {
            let bucket = result.entry(file.file_path.clone()).or_default();
            for (name, value) in contested {
                bucket.entry(name).or_insert(value);
            }
        }
    }

    env_lookups::bind(&mut result, project_ir, external_constants, scraped);
    result
}

/// Stage 1 — iterate all files and collect global-scope constructor bindings.
fn collect_bindings<'a>(project_ir: &'a ProjectIR) -> Vec<Binding<'a>> {
    let mut bindings = Vec::new();

    for file in &project_ir.files {
        for (key, assignment) in &file.assignments {
            if !matches!(key.scope, Scope::Global) {
                continue;
            }

            let class_ref = derive_class_ref(assignment);
            if let Some(class_ref) = class_ref {
                bindings.push(Binding {
                    importer_file: &file.file_path,
                    var_name: &key.variable_name,
                    class_ref,
                });
            }
        }
    }

    bindings
}

/// Derive the class reference from an assignment.
///
/// Priority:
/// 1. Non-empty `variable_type` (covers annotated bindings like `var: MyClass = MyClass()`).
/// 2. Regex match on `value` for bare constructor calls like `MyClass()`.
/// 3. `None` if neither applies.
pub(super) fn derive_class_ref(assignment: &models::Assignment) -> Option<String> {
    if !assignment.variable_type.is_empty() {
        return Some(assignment.variable_type.clone());
    }

    let captures = CONSTRUCTOR_RE.captures(assignment.value.trim())?;
    captures.get(1).map(|m| m.as_str().to_string())
}

/// Stage 2 — resolve a class name in `importer_file` to its `Entity`.
///
/// Lookup order:
/// 1. `ImportGraph::lookup` in the importer file — if resolved to `ImportKind::Entity`,
///    find the `TypedFileRecord` for the source file and locate the entity there.
/// 2. Local fallback — scan the importer file's own entities for a name match.
pub(super) fn resolve_entity<'a>(
    importer_file: &str,
    class_ref: &str,
    project_ir: &'a ProjectIR,
    file_at: FileAt<'_, 'a>,
) -> Option<&'a Entity> {
    // Primary: try import graph resolution.
    if let Some(resolved) = project_ir
        .import_graph
        .lookup(importer_file, class_ref)
        .filter(|r| matches!(r.kind, ImportKind::Entity))
        && let Some(source_record) = file_at(&resolved.source_file)
    {
        // Prefer signature match; fall back to name match.
        let entity = source_record
            .entities
            .iter()
            .find(|e| e.signature == resolved.fully_qualified_name)
            .or_else(|| source_record.entities.iter().find(|e| e.name == class_ref));

        if entity.is_some() {
            return entity;
        }
    }

    // Fallback: look for a locally-defined entity in the importer file.
    let importer_record = file_at(importer_file)?;
    importer_record
        .entities
        .iter()
        .find(|e| e.name == class_ref)
}

/// Stage 3 — emit `"var_name.field_name" -> stripped_value` into `bucket`.
///
/// Skips fields with no `initial_value` and fields whose value is empty after
/// stripping surrounding single or double quotes.
fn emit_field_defaults(
    var_name: &str,
    entity: &Entity,
    bucket: &mut AttrMap,
    settings: &SettingValues<'_>,
) {
    for field in &entity.fields {
        let Some(raw_value) = &field.initial_value else {
            continue;
        };

        let stripped = raw_value
            .trim_matches(|c: char| c == '"' || c == '\'')
            .to_string();

        // When entity field is empty, try to match its name to some external constant to get
        // value from environment variables
        if stripped.is_empty() {
            if let Some(value) = settings.lookup(&field.name) {
                bucket
                    .entry(format!("{}.{}", var_name, field.name))
                    .or_insert(value);
            }
            continue;
        }

        bucket
            .entry(format!("{}.{}", var_name, field.name))
            .or_insert(stripped);
    }
}
