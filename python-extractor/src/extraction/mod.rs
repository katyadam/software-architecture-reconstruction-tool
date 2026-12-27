mod adjacent_literals;
pub mod assignments;
pub mod callables;
pub mod calls;
pub mod common;
pub mod container_env;
pub mod endpoints;
pub mod entities;
pub mod enums;
mod env_readers;
pub mod extractor;
pub mod imports;
pub mod message_edges;
pub mod module;
pub(crate) mod module_imports;
pub mod parse;
mod post_process;
pub mod queries;
pub mod restcalls;
pub mod route_facts;

/// Applies Python-specific Pass 2 transformations without exposing framework
/// details to the extractor runtime.
pub fn post_process(files: &mut [&mut models::ir::project::TypedFileRecord]) {
    post_process::post_process(files);
}
