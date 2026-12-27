//! The variables of a method that the methods of its anonymous classes read.

use std::collections::BTreeSet;

use models::{ParsedCallable, ir::ast::NestedRef, ir::syntax::DeclaredTypes};
use tree_sitter::Tree;

use crate::extraction::{
    enclosing_lookup::get_hashed_node_value,
    endpoints::declaring_type::enclosing_type,
    fields::{bound_name, descendants},
    spring_values::{METHODS, method_around},
};

/// Tells `callables`, those of the file of `tree`, which methods of anonymous classes stand in them.
// ponytail: an anonymous class sees the variables of the nearest method only, and a local class
// none; follow all methods around them if real projects need it.
pub(in crate::extraction) fn record(
    tree: &Tree,
    code: &str,
    types: &DeclaredTypes,
    mut callables: Vec<ParsedCallable>,
) -> Vec<ParsedCallable> {
    if types.anonymous.is_empty() {
        return callables;
    }
    let nodes = descendants(tree.root_node()).into_iter();
    let methods = nodes.filter(|n| METHODS.contains(&n.kind()));
    let methods = methods.map(|method| (get_hashed_node_value(method, code), method));
    let methods: Vec<_> = methods.collect();
    for (hash, method) in &methods {
        let outer = method_around(*method).map(|n| get_hashed_node_value(n, code));
        let around = |c: &&mut ParsedCallable| Some(&c.metadata.hash) == outer.as_ref();
        // Methods with the same text can read different variables.
        let is_only = methods.iter().filter(|(other, _)| other == hash).count() == 1;
        let (Some(class), None, true) = (method.parent(), enclosing_type(*method), is_only) else {
            continue;
        };
        let Some(around) = callables.iter_mut().find(around) else {
            continue;
        };
        let own = descendants(class).into_iter().filter_map(bound_name);
        let own: BTreeSet<&str> = own.map(|name| &code[name.byte_range()]).collect();
        let bound = types.bound.get(hash).into_iter().flatten();
        let captured = bound.filter(|name| !own.contains(name.as_str()));
        around.ast.nested.push(NestedRef {
            key: String::new(),
            hash: hash.clone(),
            start: method.start_byte() as u32,
            captured: captured.cloned().collect(),
        });
    }
    callables
}
