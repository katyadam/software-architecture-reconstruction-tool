use std::collections::HashMap;

use crate::{
    Assignment, AssignmentKey, Endpoint, Entity, Import, MessageEdge, ParsedCallStatement,
    ParsedCallable, RestCall, enums::EnumDefinition, ir::language::Language,
};

/// Pass 1 output: one per source file.
///
/// Carries syntax, plus REST calls and message edges that only the syntax
/// tree can reveal (annotation-declared clients). Call-based ones are
/// identified in Pass 2, once types are resolved, and live on `TypedFileRecord`.
pub struct FileRecord {
    pub file_path: String,
    pub language: Language,

    // Raw code elements (syntax-level, per-file)
    pub imports: Vec<Import>,
    pub entities: Vec<Entity>, // Fields have raw datatype, no datatype_signature yet
    pub endpoints: Vec<Endpoint>, // URI may be incomplete (no prefix chaining)
    pub callables: Vec<ParsedCallable>,
    pub call_statements: Vec<ParsedCallStatement>, // Argument.datatype = "any" (unresolved)
    pub assignments: HashMap<AssignmentKey, Assignment>,

    // Identified enums (Python: from entities, Java: from enum declarations)
    pub enums: Vec<EnumDefinition>,

    // Java message extraction currently includes annotation- and interface-based
    // candidates that require the source tree and therefore remain Pass 1 data.
    pub raw_message_edges: Vec<MessageEdge>,

    // Declaration-based REST calls (Java Feign clients); Pass 2 appends call-based ones.
    pub raw_restcalls: Vec<RestCall>,
}

pub struct SyntacticIR {
    pub file_records: Vec<FileRecord>,
}
