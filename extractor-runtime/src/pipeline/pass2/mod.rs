use models::configuration::ServiceDescription;
use models::ir::{
    project::{ProjectIR, TypedFileRecord},
    syntax::FileRecord,
};
use python_extractor::extraction::imports::star::read_star_imports;
use statix::{class_hierarchy::build_class_hierarchy, import_graph::build_import_graph};

use crate::pipeline::pass2::{
    callables::{build_callables_by_file_hash, build_project_global_callables},
    constants::collect_constants,
    endpoints::resolve_endpoint_handlers,
    entities::resolve_entity_fields,
    identification::identify_edges,
    route_prefixes::resolve_route_prefixes,
    type_inference::resolve_call_argument_types,
};

mod assignments;
pub mod callables;
pub(crate) mod constants;
mod endpoints;
mod entities;
mod identification;
mod located_types;
mod route_attachments;
mod route_prefixes;
mod type_inference;

/// Pass 2: Produce a `ProjectIR` from all `FileRecord`s collected in Pass 1.
///
/// Implements:
///   - Import graph construction (cross-file symbol resolution)
///   - Entity field type resolution (`Field.datatype_signature` population)
///   - Call type inference (`CallStatement.invoked_on` and `Argument.datatype` population)
///   - Router composition prefixes on endpoint URIs (see `route_prefixes`)
///   - REST call and message edge identification (per-language, see `identification`)
///   - Class hierarchy building (`ClassHierarchy.parents` and `.children` population)
pub fn build_project_ir(file_records: Vec<FileRecord>) -> ProjectIR {
    build_project_ir_of(file_records, &[])
}

/// `build_project_ir` where the build modules of one of `services` see the types of each other.
pub fn build_project_ir_of(
    mut file_records: Vec<FileRecord>,
    services: &[ServiceDescription],
) -> ProjectIR {
    read_star_imports(&mut file_records);
    let import_graph = build_import_graph(&file_records);

    let mut files: Vec<TypedFileRecord> = file_records
        .into_iter()
        .map(TypedFileRecord::from)
        .collect();

    resolve_endpoint_handlers(&mut files);
    resolve_entity_fields(&mut files, &import_graph);
    resolve_call_argument_types(&mut files);
    resolve_route_prefixes(&mut files, &import_graph, services);
    identify_edges(&mut files);
    // Only the identification reads them.
    files.retain(|file| file.declared_types.grpc_services.is_empty());
    endpoints::post_process_endpoints(&mut files);
    let class_hierarchy = build_class_hierarchy(&files, &import_graph);

    let constants = collect_constants(&files);
    let callable_map = build_project_global_callables(&files);
    let callables_by_file_hash = build_callables_by_file_hash(&files);

    ProjectIR {
        files,
        import_graph,
        class_hierarchy,
        constants,
        callable_map,
        callables_by_file_hash,
    }
}
