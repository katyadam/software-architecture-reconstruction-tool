//! The base classes, methods and variables of each class.

use std::collections::BTreeMap;

use models::ir::syntax::{DeclaredClass, DeclaredTypes};
use statix::{
    strings::hash_text,
    util::{named_operands, node_text_without_comments},
};
use tree_sitter::Node;

use crate::extraction::imports::used_names::names_with_star;

use super::{
    attributes::mark_assigned,
    environment::environment_of,
    method_kinds::{abstract_kind, is_fed_by, is_property},
};

pub fn declared_types(root: Node, code: &str) -> DeclaredTypes {
    let mut types = DeclaredTypes {
        classes: declared_classes(root, code),
        mentioned: names_with_star(root, code),
        ..Default::default()
    };
    mark_assigned(&mut types, root, code);
    types
}

/// By name; classes of the same name are one with the methods of all.
fn declared_classes(root: Node, code: &str) -> BTreeMap<String, DeclaredClass> {
    let mut classes: BTreeMap<String, DeclaredClass> = BTreeMap::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        pending.extend(named_operands(node));
        let Some(name) = name_of(node, "class_definition", code) else {
            continue;
        };
        let is_second = classes.contains_key(name);
        let class = classes.entry(name.to_string()).or_default();
        let bases = node.child_by_field_name("superclasses");
        let bases = bases.map(named_operands).unwrap_or_default().into_iter();
        // `metaclass=M` is no base.
        let bases = bases.filter(|base| base.kind() != "keyword_argument");
        class
            .bases
            .extend(bases.map(|base| code[base.byte_range()].to_string()));
        let body = node.child_by_field_name("body");
        for member in body.map(named_operands).unwrap_or_default() {
            let method = member.child_by_field_name("definition").unwrap_or(member);
            if let Some(name) = name_of(method, "function_definition", code) {
                let hash = hash_text(&code[method.byte_range()]);
                mark_kind(class, name, member, code);
                let hashes = class.methods.entry(name.to_string()).or_default();
                hashes.push(hash);
            } else {
                add_variables(class, member, code);
            }
        }
        if is_second {
            let variables = class.variables.iter().map(|(name, _)| name.clone());
            class.unread.extend(variables);
            class.environment.clear();
        } else {
            class.environment = environment_of(node, code);
        }
    }
    classes
}

/// Adds what `statement`, no definition of a method, sets in the body of the class.
fn add_variables(class: &mut DeclaredClass, statement: Node, code: &str) {
    let variables = variables_in(statement, code);
    let is_plain = variables.iter().any(|(_, source)| !source.is_empty());
    // `find = other` and methods in an `if`: no definition that is known to count.
    let names = match is_plain {
        true => variables.iter().map(|(name, _)| name.clone()).collect(),
        false if is_annotation(statement) => vec![],
        false => names_in(statement, code),
    };
    for name in names {
        if let Some(hash) = class.properties.get_mut(&name) {
            hash.clear();
        }
        class.methods.entry(name).or_default().push(String::new());
    }
    class.variables.extend(variables);
}

/// Notes if the method `name` is a property, or abstract.
fn mark_kind(class: &mut DeclaredClass, name: &str, member: Node, code: &str) {
    let method = member.child_by_field_name("definition").unwrap_or(member);
    let source = &code[method.byte_range()];
    if is_property(member, code) {
        // Of two classes of the same name, no one knows which one counts.
        let is_first = !class.methods.contains_key(name);
        let hash = if is_first {
            hash_text(source)
        } else {
            String::new()
        };
        class.properties.insert(name.to_string(), hash);
    } else if let Some(hash) = class.properties.get_mut(name) {
        let mut before =
            std::iter::successors(member.prev_named_sibling(), Node::prev_named_sibling);
        let getter = before.find(|other| {
            let method = other.child_by_field_name("definition").unwrap_or(*other);
            hash_text(&code[method.byte_range()]) == *hash
        });
        if getter.is_none_or(|getter| is_fed_by(&code[getter.byte_range()], member, code)) {
            hash.clear();
        }
    }
    if let Some(is_said) = abstract_kind(member, method, code) {
        class.abstract_methods.insert(name.to_string(), is_said);
    }
}

/// Is `statement` only `x: str`, which sets nothing?
fn is_annotation(statement: Node) -> bool {
    let assignment = statement.named_child(0);
    assignment.is_some_and(|a| a.kind() == "assignment" && a.child_by_field_name("right").is_none())
}

/// The variables that a statement in the body of a class sets, with their source.
fn variables_in(statement: Node, code: &str) -> Vec<(String, String)> {
    // `a = b = value`: one assignment is the value of the other.
    let parts = std::iter::successors(statement.named_child(0), |a| a.child_by_field_name("right"));
    let (targets, value): (Vec<_>, Vec<_>) = parts.partition(|part| part.kind() == "assignment");
    let targets = targets.iter().map(|a| a.child_by_field_name("left"));
    let targets: Option<Vec<_>> = targets
        .map(|target| target.filter(|target| target.kind() == "identifier"))
        .collect();
    if let (Some(targets), [value, ..]) = (targets, &value[..])
        && !targets.is_empty()
        && !(targets.len() > 1 && reads_any(&targets, *value, code))
    {
        let source = node_text_without_comments(*value, code);
        let names = targets
            .iter()
            .map(|name| code[name.byte_range()].to_string());
        return names.map(|name| (name, source.clone())).collect();
    }
    let names = names_in(statement, code).into_iter();
    names.map(|name| (name, String::new())).collect()
}

/// Is one of `targets` read in `value`? In a chain the later ones do not get the new one.
fn reads_any(targets: &[Node], value: Node, code: &str) -> bool {
    let read = names_in(value, code);
    let mut targets = targets.iter().map(|target| &code[target.byte_range()]);
    targets.any(|target| read.iter().any(|name| name == target))
}

/// The methods and variables that a statement in the body of a class binds.
fn names_in(statement: Node, code: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut pending = vec![statement];
    while let Some(node) = pending.pop() {
        match node.kind() {
            "function_definition" => names.extend(node.child_by_field_name("name")),
            "assignment" if node.child_by_field_name("right").is_some() => {
                // Also of `a = find = x` and `find, a = x`.
                let left = node.child_by_field_name("left");
                pending.extend(node.child_by_field_name("right"));
                pending.extend(left);
            }
            "identifier" => names.push(node),
            "class_definition" | "lambda" => {}
            _ => pending.extend(named_operands(node)),
        }
    }
    let text = |name: Node| code[name.byte_range()].to_string();
    names.into_iter().map(text).collect()
}

fn name_of<'c>(node: Node, kind: &str, code: &'c str) -> Option<&'c str> {
    let name = node.child_by_field_name("name")?;
    (node.kind() == kind).then(|| &code[name.byte_range()])
}
