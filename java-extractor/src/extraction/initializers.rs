//! Code of a type outside of its methods and constructors: field initialisers, `static { }` and
//! `{ }` blocks, compact constructors and the arguments of enum constants. Each is a function
//! without a name.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use models::{
    Callable, ParsedCallStatement, ParsedCallable, RestCall,
    ir::{
        ast::{Expr, Stmt},
        project::{Sited, TypedFileRecord},
    },
};
use statix::{blocks::declare_unknown, parse_java_method};
use tree_sitter::{Node, Tree};

use crate::{
    extraction::{
        callables::enclosing_lookup::get_enclosing_element_name, calls::targets::paths_of,
        enclosing_lookup::get_hashed_node_value, objects::initializer,
        restcalls::evaluation::service_lookup::ServiceLookups, type_names::enclosing,
    },
    parsing::calls::split_receiver_and_name,
};

/// The name that the shared code has for code outside of functions. Calls and variables have the
/// [`initializer_header`] instead: two blocks can use the same name for different variables.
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

/// Names one initialiser of a file.
pub(crate) fn initializer_header(node: Node) -> String {
    format!("<module>@{}()", node.start_byte())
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
    let nodes = calls.filter_map(|call| {
        let span = call.call_span.start_byte as usize..call.call_span.end_byte as usize;
        let node = tree.root_node();
        initializer_around(node.descendant_for_byte_range(span.start, span.end)?)
    });
    let nodes: BTreeMap<_, _> = nodes.map(|node| (node.start_byte(), node)).collect();
    let parsed = nodes.into_values().filter_map(|node| {
        let class = initializer(&get_enclosing_element_name(node, code));
        let signature = class.namespace.get_signature();
        Some(ParsedCallable {
            ast: parse_java_method(&node, code).ok()?,
            metadata: Callable {
                name: INITIALIZER.to_string(),
                signature: format!("{signature}/{}", initializer_header(node)),
                hash: initializer_hash(node, code),
                file_path: file_path.to_string(),
                ..class
            },
        })
    });
    parsed.collect()
}

pub(crate) fn is_in_initializer(call: &ParsedCallStatement) -> bool {
    let function = call.metadata.enclosing_function_name.as_deref();
    function.is_some_and(|name| name.starts_with("<module>"))
}

/// The fields without a known value that `initializer` sees, so that it does not read a namesake of
/// another type.
pub(super) fn unknown_fields(
    initializer: &Callable,
    file: &TypedFileRecord,
    lookups: &ServiceLookups,
) -> Vec<Stmt> {
    let types = &file.declared_types;
    let mut names = BTreeSet::new();
    for path in paths_of(initializer, file).flat_map(enclosing) {
        let with_value = types.constants.get(path).into_iter().flat_map(|c| c.keys());
        names.extend(with_value.cloned());
        let own = |field: &String| Some(field.strip_prefix(path)?.strip_prefix('.')?.to_string());
        names.extend(types.assigned.iter().filter_map(own));
    }
    names.retain(|name| lookups.constant(&Expr::Var(name.clone())).is_none());
    names.into_iter().map(declare_unknown).collect()
}

/// Drops the initialisers of `file` in `callables` that send nothing and call none of the project's
/// `methods`, like those of loggers.
pub(super) fn drop_unused(
    callables: &mut Vec<ParsedCallable>,
    file: &TypedFileRecord,
    restcalls: &[Sited<RestCall>],
    methods: &HashSet<&str>,
) {
    let is_known = |call: &&ParsedCallStatement| {
        let called = split_receiver_and_name(&call.metadata.function_name);
        called.is_some_and(|(_, name)| methods.contains(name))
    };
    let calls = file.call_statements.iter().filter(is_known);
    let used = calls.filter_map(|c| c.metadata.enclosing_function_hash.as_ref());
    let used = used.chain(restcalls.iter().map(|c| &c.function_hash));
    let used = used.chain(file.raw_message_edges.iter().map(|m| &m.function_hash));
    let used: HashSet<&String> = used.collect();
    callables.retain(|c| c.metadata.name != INITIALIZER || used.contains(&c.metadata.hash));
}
