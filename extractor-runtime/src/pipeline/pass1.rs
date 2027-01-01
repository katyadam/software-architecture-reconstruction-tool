use models::{api::ExtractionError, ir::syntax::FileRecord};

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
    let ext = path.extension().and_then(|e| e.to_str());
    // An error, not Ok(None): callers report errors (CLI prints, service logs), so the skip is visible.
    if matches!(ext, Some("java" | "py" | "go" | "js" | "ts" | "tsx"))
        && text.len() > MAX_SOURCE_BYTES
    {
        return Err(ExtractionError::Process(format!(
            "{} bytes exceeds the {MAX_SOURCE_BYTES}-byte extraction limit",
            text.len()
        )));
    }
    match ext {
        Some("java") => java_extractor::extraction::extract_syntactic(text, file_path).map(Some),
        Some("py") => {
            python_extractor::extraction::parse::extract_syntactic(text, file_path).map(Some)
        }
        Some("go") => {
            if !go_extractor::extraction::should_extract_file(path) {
                return Ok(None);
            }
            go_extractor::extraction::extract_syntactic(text, file_path).map(Some)
        }
        Some("js") => {
            if !js_extractor::extraction::should_extract_file(path) {
                return Ok(None);
            }
            js_extractor::extraction::extract_syntactic(text, file_path).map(Some)
        }
        Some("ts") | Some("tsx") => {
            if !js_extractor::extraction::should_extract_file(path) {
                return Ok(None);
            }
            js_extractor::extraction::extract_syntactic(text, file_path).map(Some)
        }
        Some("yml") | Some("yaml") | Some("properties") => Ok(
            java_extractor::extraction::config::extract_syntactic(text, file_path),
        ),
        _ => Ok(None),
    }
}
