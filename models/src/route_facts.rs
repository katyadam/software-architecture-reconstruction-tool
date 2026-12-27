use crate::Scope;

/// Language-neutral fact about how a router contributes a URL prefix.
/// `prefix` is the raw expression text (quoted literal or identifier).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteFact {
    /// `child` is served under `parent` + `prefix`.
    Attach {
        scope: Scope,
        parent: String,
        child: String,
        prefix: String,
    },
    /// `child` of the first module found at `paths` is served under `parent` + `prefix`.
    /// `paths` are relative to the fact's directory or an ancestor, in preference order.
    AttachModule {
        scope: Scope,
        parent: String,
        paths: Vec<String>,
        child: String,
        prefix: String,
    },
    /// `child` in `child_scope` of the file `file_path` is served under `parent` + `prefix`.
    AttachIn {
        scope: Scope,
        parent: String,
        file_path: String,
        child_scope: Scope,
        child: String,
        prefix: String,
    },
    /// The first of `types` (qualified names, in preference order) declared in the fact's
    /// source root is served under `parent` + `prefix`.
    AttachType {
        scope: Scope,
        parent: String,
        types: Vec<String>,
        prefix: String,
    },
    /// `router` adds `prefix` to its own routes.
    Own {
        scope: Scope,
        router: String,
        prefix: String,
    },
}
