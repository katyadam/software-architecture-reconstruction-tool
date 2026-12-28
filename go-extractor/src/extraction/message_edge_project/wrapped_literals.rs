//! Literals in calls that return their argument: `strPtr("orders")` is `"orders"` (#189).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use models::ir::{
    ast::{Expr, Stmt},
    language::Language,
    language_rules::ProjectFiles,
    project::TypedFileRecord,
};
use models::{
    Assignment, AssignmentKey, MessageEdge, Namespace, ParsedCallStatement, ParsedCallable,
};

use crate::extraction::{
    at, distinct_edges, message_edge_strategies::identify_message_edges, module_imports::Packages,
    source_form::literal_spans,
};

/// Library functions that return their only argument, by import path.
const LIBRARY: &[(&str, &str)] = &[
    ("fmt", "Sprint"),
    ("fmt", "Sprintf"),
    ("github.com/aws/aws-sdk-go/aws", "String"),
    ("github.com/aws/aws-sdk-go-v2/aws", "String"),
    ("github.com/samber/lo", "ToPtr"),
    ("google.golang.org/protobuf/proto", "String"),
    ("k8s.io/utils/pointer", "String"),
    ("k8s.io/utils/ptr", "To"),
];

/// The parts of a file that hold source text.
pub(super) struct Texts {
    calls: Vec<ParsedCallStatement>,
    assignments: HashMap<AssignmentKey, Assignment>,
}

impl Texts {
    /// Exchanges these texts with those of `file`.
    fn swap(&mut self, file: &mut TypedFileRecord) {
        std::mem::swap(&mut self.calls, &mut file.call_statements);
        std::mem::swap(&mut self.assignments, &mut file.assignments);
    }
}

/// Takes such calls out of the arguments and assignments of `files` and identifies the
/// message edges of the changed files again. Returns the original texts by file index.
/// `read` gives a file's text, for `go.mod`.
pub(super) fn unwrap(
    files: &mut [TypedFileRecord],
    read: impl Fn(&Path) -> Option<String>,
) -> Vec<(usize, Texts)> {
    let mut changed = find(files, read);
    for (at, texts) in &mut changed {
        let file = &mut files[*at];
        texts.swap(file);
        file.raw_message_edges = edges(file, &texts.calls)
            .into_iter()
            .map(Into::into)
            .collect();
    }
    changed
}

/// Puts the `originals` back.
pub(super) fn restore(files: &mut [TypedFileRecord], originals: Vec<(usize, Texts)>) {
    for (at, mut texts) in originals {
        texts.swap(&mut files[at]);
    }
}

/// The texts of each file that has wrapped literals, without them.
fn find(files: &[TypedFileRecord], read: impl Fn(&Path) -> Option<String>) -> Vec<(usize, Texts)> {
    let is_go = |file: &&TypedFileRecord| file.language == Language::Go;
    let records: Vec<&TypedFileRecord> = files.iter().filter(is_go).collect();
    let project = ProjectFiles::new(records.iter().map(|f| f.file_path.as_str()));
    let wrappers = Wrappers {
        packages: Packages::new(&records, &project, read),
        declared: records.iter().flat_map(|file| declared(file)).collect(),
    };
    let go = files.iter().enumerate().filter(|(_, file)| is_go(file));
    go.filter_map(|(at, file)| Some((at, wrappers.unwrap_file(file)?)))
        .collect()
}

struct Wrappers<'a> {
    packages: Packages<'a>,
    /// Package directory and name of the project's own functions.
    declared: HashSet<(PathBuf, &'a str)>,
}

impl Wrappers<'_> {
    /// The texts of `file` without wrapped literals; `None` if it has none.
    fn unwrap_file(&self, file: &TypedFileRecord) -> Option<Texts> {
        let mut texts = Texts {
            calls: file.call_statements.clone(),
            assignments: file.assignments.clone(),
        };
        let calls = texts.calls.iter_mut();
        let arguments = calls.flat_map(|call| &mut call.metadata.arguments);
        let values = arguments.map(|argument| &mut argument.value).chain(
            texts
                .assignments
                .values_mut()
                .filter(|assignment| !assignment.literal)
                .map(|assignment| &mut assignment.value),
        );
        let mut found = false;
        for value in values {
            if let Some(unwrapped) = self.unwrap_text(value, file) {
                *value = unwrapped;
                found = true;
            }
        }
        found.then_some(texts)
    }

    /// `text` with each wrapped literal in place of its call; `None` if it has none.
    fn unwrap_text(&self, text: &str, file: &TypedFileRecord) -> Option<String> {
        let mut unwrapped: Option<String> = None;
        // Each round removes one level of nested calls.
        loop {
            let text = unwrapped.as_deref().unwrap_or(text);
            let mut out = String::new();
            let mut end = 0;
            for literal in literal_spans(text) {
                if let Some(call) = self.wrapping_call(text, &literal, file) {
                    out.push_str(&text[end..call.start]);
                    out.push_str(&text[literal]);
                    end = call.end;
                }
            }
            if end == 0 {
                return unwrapped;
            }
            out.push_str(&text[end..]);
            unwrapped = Some(out);
        }
    }

    /// Where the call is that has only `literal` as argument and returns it.
    fn wrapping_call(
        &self,
        text: &str,
        literal: &Range<usize>,
        file: &TypedFileRecord,
    ) -> Option<Range<usize>> {
        let open = text[..literal.start].trim_end().strip_suffix('(')?;
        let rest = text[literal.end..].trim_start().strip_prefix(')')?;
        let name = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
        let start = open.trim_end_matches(name).len();
        let content = &text[literal.start + 1..literal.end - 1];
        self.returns_argument(&open[start..], content, file)
            .then(|| start..text.len() - rest.len())
    }

    /// Whether `function`, as written in `file`, returns the literal `content` unchanged.
    fn returns_argument(&self, function: &str, content: &str, file: &TypedFileRecord) -> bool {
        let Some((package, name)) = function.split_once('.') else {
            let dir = Path::new(&file.file_path).parent().unwrap_or(Path::new(""));
            return function == "string" || self.declared.contains(&(dir.to_path_buf(), function));
        };
        let Some(import) = file.imports.iter().find(|i| i.codeword == package) else {
            return false;
        };
        let module = import.orig_module.as_str();
        if LIBRARY.contains(&(module, name)) {
            return name != "Sprintf" || !content.contains('%');
        }
        let dir = self.packages.dir_of(module, &file.file_path);
        dir.is_some_and(|dir| self.declared.contains(&(dir, name)))
    }
}

/// Message edges of `file`, each with its call arguments as in `originals`.
fn edges(file: &TypedFileRecord, originals: &[ParsedCallStatement]) -> Vec<MessageEdge> {
    let calls = file.call_statements.iter().zip(originals);
    distinct_edges(calls.flat_map(|(call, original)| {
        let edges = identify_message_edges(file, call).into_iter();
        edges.map(|edge| {
            let edge = MessageEdge {
                call_arguments: original.metadata.arguments.clone(),
                ..edge
            };
            (at(call), edge)
        })
    }))
}

/// Functions of `file` that return their argument, with the package directory.
fn declared(file: &TypedFileRecord) -> impl Iterator<Item = (PathBuf, &str)> {
    let dir = Path::new(&file.file_path).parent().unwrap_or(Path::new(""));
    file.callables
        .iter()
        .filter(|callable| is_identity(callable))
        .map(move |callable| (dir.to_path_buf(), callable.metadata.name.as_str()))
}

/// `return s`, `return &s` or a copy first: `c := s; return &c`.
fn is_identity(callable: &ParsedCallable) -> bool {
    let [parameter] = callable.metadata.parameters.as_slice() else {
        return false;
    };
    let is = |value: &Expr, name: &str| matches!(value, Expr::Var(var) if var == name);
    matches!(callable.metadata.namespace, Namespace::Module(_))
        && match callable.ast.statements.as_slice() {
            [Stmt::Return(value)] => is(value, &parameter.name),
            [
                Stmt::Declaration { name, value, .. },
                Stmt::Return(returned),
            ] => is(value, &parameter.name) && is(returned, name),
            _ => false,
        }
}
