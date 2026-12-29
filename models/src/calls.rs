use std::fmt::{self, Display};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::source_code::SourceSpan;

#[derive(Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Clone)]
pub struct Argument {
    pub assigned_variable: String,
    pub value: String,
    pub datatype: Option<String>,
}

#[derive(ToSchema, Debug, PartialEq, Eq, Serialize, Deserialize, Clone)]
pub struct CallStatement {
    pub function_name: String,
    pub arguments: Vec<Argument>,
    pub enclosing_function_name: Option<String>,
    pub enclosing_class_name: Option<String>,
    pub enclosing_function_hash: Option<String>,
    pub is_self_invoke: bool,
    pub is_super_invoke: bool,
    pub invoked_on: Option<String>,
    pub source_span: SourceSpan,

    /// True when this call sits inside a decorator/annotation rather than
    /// executable code -- e.g. Python's `@app.get("/items")`. Such calls are
    /// route declarations, not outbound calls.
    pub is_decorator: bool,
}

/// Call statement with byte spans into its file. Pass 1-3 only;
/// `EvaluatedIR` carries the plain [`CallStatement`].
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct ParsedCallStatement {
    pub metadata: CallStatement,
    /// Bytes of the call expression.
    pub call_span: SourceSpan,
    /// Bytes of the innermost enclosing function; `None` at module level.
    pub function_span: Option<SourceSpan>,
    /// Source text of each argument. Go fills `metadata.arguments` with
    /// values evaluated in scope; route facts need the raw expression,
    /// e.g. to tell the literal `"/api"` from the variable `api`.
    pub raw_arguments: Vec<String>,
    /// Go only: whether each evaluated argument is the content of a string literal.
    pub literal_arguments: Vec<bool>,
    /// Go only: the variable that holds the router which the call makes, and the bytes that see it.
    pub assigned_to: Option<(String, SourceSpan)>,
}

impl ParsedCallStatement {
    /// Bytes from the start of the enclosing function, or of the file at module level.
    pub fn offset(&self) -> u32 {
        let start = self.function_span.as_ref().map_or(0, |f| f.start_byte);
        self.call_span.start_byte.saturating_sub(start)
    }
}

impl From<ParsedCallStatement> for CallStatement {
    fn from(pc: ParsedCallStatement) -> Self {
        pc.metadata
    }
}

impl Display for CallStatement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let args = self
            .arguments
            .iter()
            .map(|a| a.to_string())
            .collect::<Vec<_>>()
            .join(", ");

        let mut prefix = String::new();
        if let Some(cls) = &self.enclosing_class_name {
            prefix.push_str(cls);
        }
        if let Some(func) = &self.enclosing_function_name {
            if !prefix.is_empty() {
                prefix.push_str("::");
            }
            prefix.push_str(func);
        }

        if prefix.is_empty() {
            write!(f, "{}({})", self.function_name, args)
        } else {
            write!(
                f,
                "{} >>> {}({}) -- INVOKED ON: {}",
                prefix,
                self.function_name,
                args,
                self.invoked_on.clone().unwrap_or("".to_string())
            )
        }
    }
}

impl Display for Argument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.assigned_variable.is_empty() {
            write!(f, "{}", self.value)
        } else {
            write!(f, "{} = {}", self.assigned_variable, self.value)
        }
    }
}
