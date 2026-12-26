//! Code of a type outside of its methods and constructors: field initialisers, `static { }` and
//! `{ }` blocks, compact constructors and the arguments of enum constants. Each is a function
//! without a name.

use std::collections::{BTreeMap, HashSet};

use models::{
    Callable, Namespace, ParsedCallStatement, ParsedCallable, RestCall,
    ir::{
        ast::{Expr, Stmt},
        project::{Sited, TypedFileRecord},
    },
};
use statix::parse_java_method;
use tree_sitter::{Node, Tree};

use crate::{
    extraction::{
        callables::enclosing_lookup::get_enclosing_element_name,
        calls::targets::{paths_of, simple_name},
        enclosing_lookup::get_hashed_node_value,
        restcalls::evaluation::service_lookup::ServiceLookups,
        type_names::enclosing,
    },
    parsing::calls::split_receiver_and_name,
};

/// The name that the shared code has for code outside of functions.
pub(crate) const INITIALIZER: &str = "<module>()";

pub(crate) fn is_initializer(node: Node) -> bool {
    let is_in = |kinds: &[&str]| node.parent().is_some_and(|p| kinds.contains(&p.kind()));
    match node.kind() {
        "field_declaration"
        | "constant_declaration"
        | "static_initializer"
        | "compact_constructor_declaration" => true,
        "block" => is_in(&["class_body", "enum_body_declarations"]),
        "argument_list" => is_in(&["enum_constant"]),
        _ => false,
    }
}

/// The initialiser that runs `node`, which is in no method: the outermost one.
pub(crate) fn initializer_around(node: Node) -> Option<Node> {
    let around = std::iter::successors(node.parent(), Node::parent);
    around.filter(|n| is_initializer(*n)).last()
}

/// Two types can have an initialiser with the same text, but other constants.
pub(crate) fn initializer_hash(node: Node, code: &str) -> String {
    let text = get_hashed_node_value(node, code);
    statix::strings::hash_text(&format!("{}:{text}", node.start_byte()))
}

/// The initialisers that `calls` are in.
pub(super) fn initializers(
    calls: &[ParsedCallStatement],
    tree: &Tree,
    code: &str,
    file_path: &str,
) -> Vec<ParsedCallable> {
    let calls = calls.iter().filter(|call| is_in_initializer(call));
    let by_start: BTreeMap<_, _> = calls
        .filter_map(|call| Some((call.function_span.as_ref()?.start_byte, call)))
        .collect();
    let parsed = by_start.into_values().filter_map(|call| {
        let (start, end) = (call.call_span.start_byte, call.call_span.end_byte);
        let root = tree.root_node();
        let node = root.descendant_for_byte_range(start as usize, end as usize)?;
        let node = initializer_around(node)?;
        let namespace = Namespace::Class(get_enclosing_element_name(node, code));
        Some(ParsedCallable {
            ast: parse_java_method(&node, code).ok()?,
            metadata: Callable {
                name: INITIALIZER.to_string(),
                signature: format!("{}/{INITIALIZER}", namespace.get_signature()),
                namespace,
                parameters: vec![],
                return_type: None,
                is_async: false,
                is_constructor: false,
                hash: call.metadata.enclosing_function_hash.clone()?,
                file_path: file_path.to_string(),
            },
        })
    });
    parsed.collect()
}

pub(crate) fn is_in_initializer(call: &ParsedCallStatement) -> bool {
    call.metadata.enclosing_function_name.as_deref() == Some(INITIALIZER)
}

/// The fields without a known value that `initializer` sees, so that it does not read a namesake of
/// another type.
pub(super) fn unknown_fields(
    initializer: &Callable,
    file: &TypedFileRecord,
    lookups: &ServiceLookups,
) -> Vec<Stmt> {
    let types = paths_of(initializer, file).flat_map(enclosing);
    let fields = types.filter_map(|path| file.declared_types.constants.get(path));
    let names = fields.flatten().map(|(name, _)| name.clone());
    let unknown = names.filter(|name| lookups.constant(&Expr::Var(name.clone())).is_none());
    unknown
        .map(|name| Stmt::Declaration {
            name,
            dtype: None,
            value: Expr::Empty,
        })
        .collect()
}

/// The names of the methods in `files`.
pub(super) fn method_names<'a>(files: &[&'a TypedFileRecord]) -> HashSet<&'a str> {
    let methods = files.iter().flat_map(|f| &f.callables);
    methods.map(|m| simple_name(&m.metadata.name)).collect()
}

/// Drops the initialisers in `callables`, those of `file`, that send nothing and call none of
/// `method_names`, like those of loggers.
pub(super) fn drop_unused(
    callables: &mut Vec<ParsedCallable>,
    file: &TypedFileRecord,
    restcalls: &[Sited<RestCall>],
    method_names: &HashSet<&str>,
) {
    let calls = file.call_statements.iter().filter(|c| is_in_initializer(c));
    let calls = calls.filter(|call| {
        let called = split_receiver_and_name(&call.metadata.function_name);
        called.is_some_and(|(_, name)| method_names.contains(name))
    });
    let messages = file.raw_message_edges.iter().map(|m| &m.function_hash);
    let used: HashSet<&String> = calls
        .filter_map(|c| c.metadata.enclosing_function_hash.as_ref())
        .chain(restcalls.iter().map(|c| &c.function_hash))
        .chain(messages)
        .collect();
    callables.retain(|c| c.metadata.name != INITIALIZER || used.contains(&c.metadata.hash));
}
