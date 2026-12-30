use models::ir::{language::Language, project::TypedFileRecord};

/// Runs language-owned edge identification stages from the shared Pass 2 pipeline.
pub(crate) trait IdentificationBackend: Sync {
    /// Identifies edges in one type-resolved file.
    fn identify(&self, _file: &mut TypedFileRecord) {}

    /// Identifies or resolves edges that require context from files in the same project.
    fn resolve_project_edges(&self, _files: &mut [TypedFileRecord]) {}
}

struct JavaBackend;
struct PythonBackend;
struct GoBackend;
/// Files of no supported language: nothing to identify.
struct NoBackend;

static JAVA: JavaBackend = JavaBackend;
static PYTHON: PythonBackend = PythonBackend;
static GO: GoBackend = GoBackend;
static NONE: NoBackend = NoBackend;

/// Returns the identification backend for one source language.
pub(crate) fn strategy(language: &Language) -> &'static dyn IdentificationBackend {
    match language {
        Language::Java => &JAVA,
        Language::Python => &PYTHON,
        Language::Go => &GO,
        Language::Unknown => &NONE,
    }
}

impl IdentificationBackend for JavaBackend {
    fn resolve_project_edges(&self, files: &mut [TypedFileRecord]) {
        java_extractor::extraction::identify(files);
    }
}

impl IdentificationBackend for PythonBackend {
    fn identify(&self, file: &mut TypedFileRecord) {
        python_extractor::extraction::parse::identify(file);
    }

    fn resolve_project_edges(&self, files: &mut [TypedFileRecord]) {
        python_extractor::extraction::message_edges::grpc::resolve(files);
        python_extractor::extraction::message_edges::kafka::receivers::drop_foreign(files);
        python_extractor::extraction::restcalls::evaluation::overrides::mark_replaced(files);
        python_extractor::extraction::restcalls::evaluation::filled_objects::mark_filled(files);
    }
}

impl IdentificationBackend for GoBackend {
    fn identify(&self, file: &mut TypedFileRecord) {
        go_extractor::extraction::identify(file);
    }

    fn resolve_project_edges(&self, files: &mut [TypedFileRecord]) {
        go_extractor::extraction::drop_uncalled_sends(files);
        go_extractor::extraction::mark_unknown_hosts(files);
        go_extractor::extraction::resolve_project_message_edges(files);
    }
}

impl IdentificationBackend for NoBackend {}
