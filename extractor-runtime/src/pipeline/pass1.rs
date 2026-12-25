use models::{
    api::ExtractionError,
    ir::{language::Language, syntax::FileRecord},
};

/// Larger Java, Python and Go files are skipped: real source files are far smaller, and the
/// extractors hold whole files and their syntax trees in memory.
pub const MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;

/// Counterpart to [`dispatch`]: extracts a single file into a [`FileRecord`]
/// (Pass 1 only — no cross-file resolution).
pub fn dispatch_syntactic(
    text: &str,
    file_path: &str,
) -> Result<Option<FileRecord>, ExtractionError> {
    let path = std::path::Path::new(file_path);
    let language = Language::from_path(file_path);
    // An error, not Ok(None): callers report errors (CLI prints, service logs), so the skip is visible.
    let source = matches!(language, Language::Java | Language::Python | Language::Go);
    if source && text.len() > MAX_SOURCE_BYTES {
        return Err(ExtractionError::Process(format!(
            "{} bytes exceeds the {MAX_SOURCE_BYTES}-byte extraction limit",
            text.len()
        )));
    }
    match language {
        Language::Java => java_extractor::extraction::extract_syntactic(text, file_path).map(Some),
        Language::Python => {
            python_extractor::extraction::parse::extract_syntactic(text, file_path).map(Some)
        }
        Language::Go => {
            if !go_extractor::extraction::should_extract_file(path) {
                return Ok(go_extractor::extraction::grpc_definitions(text, file_path));
            }
            go_extractor::extraction::extract_syntactic(text, file_path).map(Some)
        }
        // Config files are not a source language but still feed Java's config extraction.
        Language::Unknown => match path.extension().and_then(|e| e.to_str()) {
            Some("yml") | Some("yaml") | Some("properties") => Ok(
                java_extractor::extraction::config::extract_syntactic(text, file_path),
            ),
            Some("proto") => Ok(statix::grpc_services::proto_record(text, file_path)),
            _ => Ok(None),
        },
    }
}
