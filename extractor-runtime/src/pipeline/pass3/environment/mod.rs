//! The values that names have in a file: constants, imports, attributes and environment variables.

mod constants;
pub mod env_lookups;
pub(super) mod file_env;
mod imported_modules;
pub mod pass_attr;
pub mod pass_module;
pub(super) mod settings_fields;
pub(super) mod settings_parameters;
