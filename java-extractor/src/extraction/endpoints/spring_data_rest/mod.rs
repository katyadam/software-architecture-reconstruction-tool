//! Endpoints that Spring Data REST serves for repository interfaces.
//!
//! A repository interface has no handler methods: its supertypes and its own methods tell which
//! endpoints exist. The path in front of them, and whether an interface without an annotation is
//! served at all, stand in other files of the module (`module.rs`).

mod default_path;
mod module;
mod repositories;

use models::ir::{language::Language, project_root};

pub use module::bind;
pub(crate) use module::root as module_root;
pub(crate) use repositories::repository_endpoints;

/// Directory of the main code of a module.
const SOURCES: &str = "src/main/";

/// Test code serves and configures nothing. The name of a package or a directory above does not
/// make main code a test.
fn is_test(path: &str) -> bool {
    !project_root::below(path).contains(SOURCES) && Language::Java.is_test_path(path)
}

/// `Endpoint::router_variable` until `bind`: the annotation says that the repository is served.
const ANNOTATED: &str = "@RepositoryRestResource";
/// The same for a public repository, which is served only where Spring Data REST is in use.
const PUBLIC: &str = "@public";
