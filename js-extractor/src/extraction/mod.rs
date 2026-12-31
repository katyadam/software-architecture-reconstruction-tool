use std::{collections::HashMap, path::Path};

use models::{
    api::ExtractionError,
    ir::{language::Language, syntax::FileRecord},
};
use tree_sitter::Parser;

use crate::extraction::{
    calls::extractor::CallStatementsExtractor,
    endpoints::EndpointsExtractor,
    extractor::Extractor,
    restcalls::RestCallsExtractor,
};

pub mod calls;
pub mod endpoints;
pub mod extractor;
pub mod queries;
pub mod restcalls;

pub fn should_extract_file(path: &Path) -> bool {
    let p = path.to_string_lossy();
    !p.contains("/test/") && !p.contains("\\test\\")
}

pub fn extract_syntactic(code: &str, file_name: &str) -> Result<FileRecord, ExtractionError> {
    let is_ts = file_name.ends_with(".ts") || file_name.ends_with(".tsx");
    let mut parser = Parser::new();
    if is_ts {
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .map_err(|_| ExtractionError::Process("Error loading TypeScript grammar".into()))?;
    } else {
        parser
            .set_language(&tree_sitter_javascript::LANGUAGE.into())
            .map_err(|_| ExtractionError::Process("Error loading JavaScript grammar".into()))?;
    }

    let tree = parser
        .parse(code, None)
        .ok_or_else(|| ExtractionError::Process("Error parsing JavaScript/TypeScript source".into()))?;

    let mut calls = None;
    let mut endpoints = None;
    let mut restcalls = None;

    rayon::scope(|s| {
        s.spawn(|_| calls = Some(CallStatementsExtractor.extract(code, &tree, file_name)));
        s.spawn(|_| endpoints = Some(EndpointsExtractor.extract(code, &tree, file_name)));
        s.spawn(|_| restcalls = Some(RestCallsExtractor.extract(code, &tree, file_name)));
    });

    Ok(FileRecord {
        file_path: file_name.to_string(),
        language: Language::JavaScript,
        imports: vec![],
        entities: vec![],
        endpoints: endpoints.unwrap_or_default(),
        callables: vec![],
        call_statements: calls.unwrap_or_default(),
        assignments: HashMap::new(),
        enums: vec![],
        raw_message_edges: vec![],
        raw_restcalls: restcalls.unwrap_or_default(),
    })
}
