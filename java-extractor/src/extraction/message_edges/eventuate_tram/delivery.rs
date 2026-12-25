//! Which messages reach which handler.
//!
//! The framework writes the runtime class of a message into its header, and runs a handler only
//! if the name of its class is equal. A message has to be created before it is sent, so a sender
//! that only tells a base type sends the subtypes that the project creates.

use std::collections::BTreeSet;

use models::{
    MessageEdge, MessageRole,
    ir::{
        language::Language,
        project::{Sited, TypedFileRecord},
    },
};

use super::{ANY_SUBTYPE, CLASS, COMMAND, DOMAIN_EVENT, PACKAGE, SAGAS, is_unresolved};
use crate::{
    extraction::{
        type_imports::{TypeIndex, resolve as declaration},
        type_names::{explicit_import, in_package, wildcard_candidates},
    },
    parsing::calls::split_receiver_and_name,
};

/// The edges of `identify`, by file, with known classes. A sender gets one for each class.
pub(super) fn resolve(
    files: &[TypedFileRecord],
    index: &TypeIndex,
) -> Vec<Vec<Sited<MessageEdge>>> {
    let messages = Messages::of(files, index);
    let of_file = |file: &TypedFileRecord| {
        let edges = file.raw_message_edges.iter().filter(|e| is_unresolved(e));
        edges.flat_map(|e| messages.edges(e, file)).collect()
    };
    files.iter().map(of_file).collect()
}

/// `a.b.Outer.Inner`, the qualified name of the class written `name` in `file`.
pub(in crate::extraction::message_edges) fn qualified(
    name: &str,
    file: &TypedFileRecord,
    index: &TypeIndex,
) -> String {
    if let Some((declaring, path)) = declaration(name, file, index) {
        return in_package(&declaring.declared_types.package, &path);
    }
    // Written with its package.
    if name.starts_with(|c: char| c.is_lowercase()) {
        return name.to_string();
    }
    // The project declares every class of its own packages, so a wildcard import comes first.
    let is_framework =
        |c: &&String| [DOMAIN_EVENT, COMMAND].contains(&c.as_str()) || SAGAS.contains(&c.as_str());
    let candidates = wildcard_candidates(name, &file.imports);
    let candidate = candidates.iter().find(is_framework).or(candidates.first());
    explicit_import(name, &file.imports)
        .or(candidate.cloned())
        .unwrap_or_else(|| in_package(&file.declared_types.package, name))
}

/// `a.b.Outer.Inner` -> `a.b.Outer$Inner`, what `Class.getName()` returns.
pub(super) fn binary_name(qualified: &str) -> String {
    let is_type = |part: &str| part.starts_with(|c: char| c.is_uppercase());
    let parts: Vec<&str> = qualified.split('.').collect();
    let outer = parts.iter().position(|p| is_type(p));
    let (package, types) = parts.split_at(outer.unwrap_or(parts.len() - 1));
    in_package(&package.join("."), &types.join("$"))
}

/// The message class that `edge` names, without its marks.
fn written(edge: &MessageEdge) -> Option<&str> {
    let class = edge.routing_key.as_deref()?.strip_suffix(CLASS)?;
    Some(class.strip_prefix(ANY_SUBTYPE).unwrap_or(class))
}

struct Messages<'e, 'a> {
    index: &'e TypeIndex<'a>,
    /// Handled classes that production code creates.
    created: BTreeSet<String>,
    /// The same with test code.
    created_in_tests: BTreeSet<String>,
}

impl<'e, 'a> Messages<'e, 'a> {
    fn of(files: &[TypedFileRecord], index: &'e TypeIndex<'a>) -> Self {
        let java = || files.iter().filter(|f| f.language == Language::Java);
        let handled: BTreeSet<String> = java()
            .flat_map(|f| f.raw_message_edges.iter().map(move |e| (f, e)))
            .filter(|(_, e)| e.role == MessageRole::Consumer && is_unresolved(e))
            .filter_map(|(f, e)| Some(qualified(written(e)?, f, index)))
            .collect();
        let mut created = BTreeSet::new();
        let mut created_in_tests = BTreeSet::new();
        for file in java() {
            let classes = created_in(file, &handled, index);
            if !Language::Java.is_test_path(&file.file_path) {
                created.extend(classes.clone());
            }
            created_in_tests.extend(classes);
        }
        Self {
            index,
            created,
            created_in_tests,
        }
    }

    /// `edge` of `file` for each class that it can carry.
    fn edges(&self, edge: &Sited<MessageEdge>, file: &TypedFileRecord) -> Vec<Sited<MessageEdge>> {
        let mut edge = edge.clone();
        if let Some(class) = edge.topic.as_deref().and_then(|t| t.strip_suffix(CLASS)) {
            let channel = binary_name(&qualified(class, file, self.index));
            edge.destination = format!("\"{channel}\"");
            edge.topic = Some(edge.destination.clone());
        }
        let Some(class) = written(&edge).map(|c| qualified(c, file, self.index)) else {
            return Vec::new();
        };
        let key = edge.routing_key.as_deref().unwrap_or_default();
        let sent = match key.starts_with(ANY_SUBTYPE) {
            true => self.subtypes(&class, file),
            false => vec![binary_name(&class)],
        };
        let edges = sent.into_iter().map(|class| {
            let mut edge = edge.clone();
            edge.routing_key = Some(format!("\"{class}\""));
            edge
        });
        edges.collect()
    }

    /// The created classes that are a `base`. Without one, `base` itself with a mark that equals
    /// no class name, so that the sender stays visible.
    fn subtypes(&self, base: &str, sender: &TypedFileRecord) -> Vec<String> {
        let created = match Language::Java.is_test_path(&sender.file_path) {
            true => &self.created_in_tests,
            false => &self.created,
        };
        let found = created.iter().filter(|class| self.is_a(class, base));
        let found: Vec<String> = found.map(|class| binary_name(class)).collect();
        match found.is_empty() {
            true => vec![format!("{ANY_SUBTYPE}{base}")],
            false => found,
        }
    }

    /// Whether `class` can be a `base`. A class from outside the project has unknown supertypes,
    /// but none that the project declares.
    fn is_a(&self, class: &str, base: &str) -> bool {
        let is_unknown = |class: &String| {
            !self.index.contains_key(class)
                && !["java.", PACKAGE]
                    .iter()
                    .any(|known| class.starts_with(known))
        };
        let classes = with_supertypes(class, self.index);
        // A base from outside, or a type parameter, tells nothing.
        let is_vague = || !base.starts_with(PACKAGE) || classes.iter().any(is_unknown);
        classes.contains(base) || !self.index.contains_key(base) && is_vague()
    }
}

/// `class` and all its supertypes, by qualified name.
pub(in crate::extraction::message_edges) fn with_supertypes(
    class: &str,
    index: &TypeIndex,
) -> BTreeSet<String> {
    let mut pending = vec![class.to_string()];
    let mut seen = BTreeSet::new();
    while let Some(class) = pending.pop() {
        if !seen.insert(class.clone()) {
            continue;
        }
        for file in index.get(&class).into_iter().flatten() {
            let types = &file.declared_types;
            let path = types.path_of(&class);
            let supertypes = path.and_then(|p| types.supertypes.get(p));
            let supertypes = supertypes.into_iter().flatten();
            pending.extend(supertypes.map(|s| qualified(s, file, index)));
        }
    }
    seen
}

/// Which classes of `handled` does `file` create: `new X(..)`, `X::new` as an argument, or a call
/// of a generated factory?
fn created_in(
    file: &TypedFileRecord,
    handled: &BTreeSet<String>,
    index: &TypeIndex,
) -> BTreeSet<String> {
    let simple = |name: &str| name.rsplit('.').next().unwrap_or(name).to_string();
    let names: BTreeSet<String> = handled.iter().map(|h| simple(h)).collect();
    let calls = file.call_statements.iter();
    let classes = calls.flat_map(|call| {
        let (receiver, name) =
            split_receiver_and_name(&call.metadata.function_name).unwrap_or_default();
        let name = name.split('<').next().unwrap_or(name);
        let created = match (receiver, name) {
            ("", _) => name.to_string(),
            // By Lombok, in no code. Other factories have a `new` in their own code.
            (_, "builder" | "of") => receiver.to_string(),
            _ => format!("{receiver}.{name}"),
        };
        let references = call.raw_arguments.iter();
        let references = references.filter_map(|a| Some(a.strip_suffix("::new")?.to_string()));
        references.chain([created])
    });
    let known = classes.filter(|class| names.contains(&simple(class)));
    let known = known.map(|class| qualified(&class, file, index));
    known.filter(|class| handled.contains(class)).collect()
}
