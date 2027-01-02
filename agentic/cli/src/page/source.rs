//! Line and code of an element. `RestCall::source_span` covers the whole class, so both come from
//! the call statements of the project.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::fs;

use agentic_models::CodeElement;
use models::ir::project::{ProjectIR, TypedFileRecord};
use models::{CommunicationProtocol, HttpMethod, MessageEdge, ParsedCallStatement, RestCall};
use serde::Serialize;

const BEFORE: usize = 2;
const AFTER: usize = 9;
/// Lines of a function that holds the call at an unknown place.
const AFTER_START: usize = 24;
const MODULE: &str = "<module>()";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    pub line: usize,
    /// The line of the call itself, else the one where its function starts.
    pub is_call: bool,
    pub code: Excerpt,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Excerpt {
    pub first_line: usize,
    pub lines: Vec<String>,
}

pub struct Sources<'a> {
    files: HashMap<&'a str, &'a TypedFileRecord>,
    /// `None` for a file that cannot be read.
    texts: RefCell<HashMap<String, Option<String>>>,
}

impl<'a> Sources<'a> {
    pub fn new(project: &'a ProjectIR) -> Self {
        let files = project.files.iter();
        Self {
            files: files.map(|f| (f.file_path.as_str(), f)).collect(),
            texts: RefCell::default(),
        }
    }

    /// `None` where the place is not known for sure.
    pub fn place(&self, element: &CodeElement) -> Option<Place> {
        let file = self.files.get(element.file())?;
        let mut texts = self.texts.borrow_mut();
        let text = texts
            .entry(file.file_path.clone())
            .or_insert_with(|| fs::read_to_string(&file.file_path).ok())
            .as_deref()?;
        let hash = match element {
            CodeElement::RestCall(c) => &c.function_hash,
            CodeElement::Endpoint(e) => &e.function_hash,
            CodeElement::Message(m) => &m.function_hash,
            CodeElement::Route(_) => return None,
        };
        if hash.is_empty() {
            return None;
        }
        if let Some(at) = call_start(file, hash, element, text) {
            return Some(place(text, at, BEFORE, AFTER));
        }
        let (start, end) = function_span(file, hash, element.function_name(), text)?;
        let after = match element {
            CodeElement::Endpoint(_) => AFTER,
            _ => AFTER_START,
        };
        let found = place(&text[..end], start, 0, after);
        Some(Place {
            is_call: false,
            ..found
        })
    }
}

/// The calls in the function `hash`. Those of a module have no function.
fn calls_in<'f>(
    file: &'f TypedFileRecord,
    (hash, name): (&'f str, &'f str),
) -> impl Iterator<Item = &'f ParsedCallStatement> {
    let calls = file.call_statements.iter();
    calls.filter(move |c| match &c.function_span {
        Some(_) => c.metadata.enclosing_function_hash.as_deref() == Some(hash),
        None => name == MODULE,
    })
}

/// The first byte of the call behind `element`, if only one call fits.
fn call_start(
    file: &TypedFileRecord,
    hash: &str,
    element: &CodeElement,
    text: &str,
) -> Option<usize> {
    let offset = match element {
        CodeElement::RestCall(call) => {
            let raw = file.raw_restcalls.iter();
            let raw = raw.filter(|r| r.function_hash == hash);
            only_offset(raw.map(|r| (r.offset, fits_call(r, call))))
        }
        CodeElement::Message(edge) => {
            let raw = file.raw_message_edges.iter();
            let raw = raw.filter(|r| r.function_hash == hash);
            only_offset(raw.map(|r| (r.offset, fits_edge(r, edge))))
        }
        CodeElement::Endpoint(_) | CodeElement::Route(_) => None,
    }?;
    // Functions of equal text in one file can share a hash.
    let starts: BTreeSet<(u32, u32)> = calls_in(file, (hash, element.function_name()))
        .filter(|c| c.offset() == offset)
        .map(|c| (c.call_span.start_byte, c.call_span.end_byte))
        .collect();
    let start = only(starts.iter().map(|(start, _)| *start))? as usize;
    let end = starts.iter().map(|(_, end)| *end).max()? as usize;
    // Python files with `environs` are parsed in a form with other offsets.
    let code = text.get(start..end)?;
    let is_call = code.ends_with(')') && !text[..start].ends_with(is_name);
    is_call.then_some(start)
}

fn fits_call(raw: &RestCall, call: &RestCall) -> bool {
    let method = &raw.http_method;
    (*method == HttpMethod::Unknown || *method == call.http_method)
        && raw.call_arguments == call.call_arguments
}

fn fits_edge(raw: &MessageEdge, edge: &MessageEdge) -> bool {
    raw.role == edge.role
        && raw.protocol == edge.protocol
        // Other destinations get their values later.
        && (raw.protocol != CommunicationProtocol::Grpc || raw.destination == edge.destination)
        && raw.call_arguments == edge.call_arguments
}

/// The offset that all fitting elements share; of all elements if none fits.
fn only_offset(raw: impl Iterator<Item = (Option<u32>, bool)>) -> Option<u32> {
    let raw: Vec<_> = raw.collect();
    let any_fits = raw.iter().any(|(_, fits)| *fits);
    let raw = raw.iter().filter(|(_, fits)| *fits || !any_fits);
    only(raw.map(|(offset, _)| *offset))?
}

fn only<T: PartialEq>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let first = items.next()?;
    items.all(|i| i == first).then_some(first)
}

/// The bytes of the function `hash`, as its calls tell them. Without calls in it, Java and Python
/// keep its start, and the end is that of the file.
fn function_span(
    file: &TypedFileRecord,
    hash: &str,
    name: &str,
    text: &str,
) -> Option<(usize, usize)> {
    let of_calls = calls_in(file, (hash, name)).filter_map(|c| c.function_span.as_ref());
    let of_calls: BTreeSet<_> = of_calls.map(|f| (f.start_byte, f.end_byte)).collect();
    let of_callables = file.callables.iter();
    let of_callables = of_callables.filter(|c| c.metadata.hash == hash && c.ast.start > 0);
    let starts = of_calls.iter().map(|(start, _)| *start);
    let start = only(starts.chain(of_callables.map(|c| c.ast.start)))? as usize;
    let end = of_calls
        .first()
        .map_or(text.len(), |(_, end)| *end as usize);
    let code = text.get(start..end)?;
    let is_start = !text[..start].ends_with(is_name);
    (is_start && is_header(code, short_name(name))).then_some((start, end))
}

/// Does a function `name` start here? Nothing but annotations, modifiers and a result type may
/// come before the name.
fn is_header(text: &str, name: &str) -> bool {
    let (mut depth, mut in_string, mut before) = (0, false, ' ');
    for (at, c) in text.char_indices() {
        match c {
            '"' => in_string = !in_string,
            _ if in_string => {}
            '(' => depth += 1,
            ')' => depth -= 1,
            '{' | ';' if depth == 0 => return false,
            _ if depth == 0 && !is_name(before) && is_word(&text[at..], name) => return true,
            _ => {}
        }
        before = c;
    }
    false
}

/// Is `name` the first word of `text`?
fn is_word(text: &str, name: &str) -> bool {
    let rest = text.strip_prefix(name);
    !name.is_empty() && rest.is_some_and(|rest| !rest.starts_with(is_name))
}

/// `send` of `void send(String val)` and of `func (c *Client) send(val string) error`.
fn short_name(signature: &str) -> &str {
    let signature = match signature.strip_prefix("func (") {
        Some(method) => method.split_once(')').map_or(method, |(_, rest)| rest),
        None => signature,
    };
    let head = signature.split('(').next().unwrap_or_default().trim_end();
    head.rsplit(|c| !is_name(c)).next().unwrap_or_default()
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The line of the call at the byte `at`, with the lines around it.
fn place(text: &str, at: usize, before: usize, after: usize) -> Place {
    let line = text[..at].matches('\n').count() + 1;
    let first_line = line.saturating_sub(before).max(1);
    let lines = text.lines().skip(first_line - 1);
    let lines = lines.take(line - first_line + 1 + after);
    Place {
        line,
        is_call: true,
        code: Excerpt {
            first_line,
            lines: lines.map(str::to_string).collect(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_offsets_are_no_place() {
        let of = |raw: &[(Option<u32>, bool)]| only_offset(raw.iter().copied());
        assert_eq!(of(&[(Some(4), true), (Some(4), true)]), Some(4));
        assert_eq!(of(&[(Some(4), true), (Some(9), true)]), None);
        assert_eq!(of(&[(Some(4), true), (Some(9), false)]), Some(4));
        assert_eq!(of(&[(Some(4), false), (Some(9), false)]), None);
        assert_eq!(of(&[(None, true)]), None);
        assert_eq!(of(&[]), None);
    }

    #[test]
    fn names_of_signatures() {
        for signature in [
            "void send(String val)",
            "func (c *Client) send(val string) error",
            "func send(val string)",
            "send(self, val: str) -> None",
        ] {
            assert_eq!(short_name(signature), "send");
        }
    }

    #[test]
    fn headers_of_functions() {
        for header in [
            "@Get(\"/a/{id}\") @Roles({A, B})\npublic void send(String v) {",
            "func (c *Client) send(val string) error {",
            "async def send(self):",
            "State send();",
        ] {
            assert!(is_header(header, "send"), "{header}");
        }
        assert!(is_header("func f() {", "f"));
        assert!(is_header("def d():", "d"));
        for other in ["{ send(); }", "void sender() {", "x; void send() {", ""] {
            assert!(!is_header(other, "send"), "{other}");
        }
    }

    #[test]
    fn excerpt_starts_before_the_call() {
        let text = "a\nb\nc\nd()\ne";
        let found = place(text, 6, 2, 9);
        assert_eq!((found.line, found.code.first_line), (4, 2));
        assert_eq!(found.code.lines, ["b", "c", "d()", "e"]);
        assert_eq!(place(text, 0, 2, 9).code.first_line, 1);
        assert_eq!(place(text, 2, 0, 1).code.lines, ["b", "c"]);
    }
}
