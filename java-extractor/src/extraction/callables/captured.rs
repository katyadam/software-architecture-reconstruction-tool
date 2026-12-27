//! The variables of a method that the methods of its anonymous classes read.

use std::collections::{BTreeMap, BTreeSet};

use models::{
    ParsedCallable,
    ir::{ast::NestedRef, syntax::DeclaredTypes},
};
use tree_sitter::Node;

use crate::extraction::{
    enclosing_lookup::get_hashed_node_value,
    endpoints::declaring_type::TYPE_KINDS,
    fields::{bound_name, descendants},
    spring_values::METHODS,
};

/// Tells `callables`, those of the file of `root`, which methods of anonymous classes stand in them.
// ponytail: an anonymous class sees the variables of the nearest method only, and one in an
// initialiser none; follow all methods around it if real projects need it.
pub(in crate::extraction) fn record(
    root: Node,
    code: &str,
    types: &DeclaredTypes,
    callables: &mut [ParsedCallable],
) {
    if types.anonymous.is_empty() {
        return;
    }
    let mut by_hash: BTreeMap<String, Vec<Node>> = BTreeMap::new();
    let nodes = descendants(root).into_iter();
    for method in nodes.filter(|n| METHODS.contains(&n.kind())) {
        let hash = get_hashed_node_value(method, code);
        by_hash.entry(hash).or_default().push(method);
    }
    for (hash, methods) in &by_hash {
        // Methods with the same text can read different variables.
        let ([method], Some(bound)) = (&methods[..], types.bound.get(hash)) else {
            continue;
        };
        let Some((class, outer)) = class_in_method(*method) else {
            continue;
        };
        let outer = get_hashed_node_value(outer, code);
        let text = |node: Node| code[node.byte_range()].to_string();
        let own = descendants(class).into_iter().filter_map(bound_name);
        let own: BTreeSet<String> = own.map(text).collect();
        let read = descendants(*method).into_iter();
        let read = read.filter(|n| n.kind() == "identifier").map(text);
        let read: BTreeSet<String> = read.collect();
        let captured = read.intersection(bound).filter(|name| !own.contains(*name));
        let nested = NestedRef {
            key: String::new(),
            hash: hash.clone(),
            start: method.start_byte() as u32,
            captured: captured.cloned().collect(),
        };
        let mut around = callables.iter_mut();
        if let Some(around) = around.find(|c| c.metadata.hash == outer) {
            around.ast.nested.push(nested);
        }
    }
}

/// The body of the anonymous class that declares `method`, and the method around that.
fn class_in_method(method: Node) -> Option<(Node, Node)> {
    let class = method.parent()?;
    let created = class.parent()?;
    let mut around = std::iter::successors(created.parent(), Node::parent)
        .take_while(|n| !TYPE_KINDS.contains(&n.kind()));
    let outer = around.find(|n| METHODS.contains(&n.kind()))?;
    (created.kind() == "object_creation_expression").then_some((class, outer))
}
