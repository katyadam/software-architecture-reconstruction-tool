use std::{collections::HashMap, path::Path};

use models::{
    api::ExtractionError,
    ir::{language::Language, syntax::FileRecord},
};
use tree_sitter::Parser;

use crate::extraction::{
    calls::extractor::CallStatementsExtractor,
    extractor::Extractor,
    message_edges::MessageEdgesExtractor,
};

pub mod calls;
pub mod extractor;
pub mod message_edges;
pub mod queries;

/// Skip test, spec, and e2e files.
pub fn should_extract_file(path: &Path) -> bool {
    let p = path.to_string_lossy();
    if p.contains("/test/") || p.contains("\\test\\") || p.contains("/e2e/") || p.contains("\\e2e\\") {
        return false;
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    !stem.ends_with(".spec") && !stem.ends_with(".test")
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
    let mut message_edges = None;

    rayon::scope(|s| {
        s.spawn(|_| calls = Some(CallStatementsExtractor.extract(code, &tree, file_name)));
        s.spawn(|_| message_edges = Some(MessageEdgesExtractor.extract(code, &tree, file_name)));
    });

    Ok(FileRecord {
        file_path: file_name.to_string(),
        language: Language::JavaScript,
        imports: vec![],
        entities: vec![],
        endpoints: vec![],
        callables: vec![],
        call_statements: calls.unwrap_or_default(),
        assignments: HashMap::new(),
        enums: vec![],
        raw_message_edges: message_edges.unwrap_or_default(),
    })
}
