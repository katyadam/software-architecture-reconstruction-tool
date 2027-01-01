//! Attributes that code sets other than by `self.x = value` in a method.

use models::ir::syntax::{DeclaredClass, DeclaredTypes};
use statix::{strings::unquote, util::named_operands};
use tree_sitter::Node;

/// Stands for every attribute of the object.
pub const ALL_ATTRIBUTES: &str = "__dict__";

/// Stands in `assigned` for the variable `name` that code binds or changes in a way that the
/// statements of its function do not show; no attribute name.
pub fn rebound(name: &str) -> String {
    format!("global {name}")
}

/// Stands in `assigned` for a `name` that a class, an import, a loop or a `global` binds in the
/// module itself, not in a function or class.
pub fn of_module(name: &str) -> String {
    format!("module {name}")
}

/// Stands in `assigned` for a dictionary or list called `name` whose items code changes, or that
/// gets a second name.
pub fn changed_items(name: &str) -> String {
    format!("item {name}")
}

/// Adds those of the own object to `unread` of its class, those of other objects to `assigned`.
pub fn mark_assigned(types: &mut DeclaredTypes, root: Node, code: &str) {
    let text = |node: Node| code[node.byte_range()].to_string();
    let mut pending = vec![(root, false)];
    while let Some((node, is_target)) = pending.pop() {
        let target = match node.kind() {
            "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause" => {
                node.child_by_field_name("left")
            }
            "as_pattern" => node.child_by_field_name("alias"),
            "named_expression" => node.child_by_field_name("name"),
            _ => None,
        };
        // `a.b.c = 1` and `a.b[0] = 1` do not set `b`.
        let is_inner = matches!(node.kind(), "attribute" | "subscript");
        pending.extend(named_operands(node).into_iter().map(|child| {
            let is_part = is_target && !is_inner;
            (child, is_part || Some(child) == target)
        }));
        mark_names(types, node, is_target, code);
        if let Some(changed) = changed_by(node, is_target, code) {
            let name = text(changed);
            let last = name.rsplit('.').next().unwrap_or(&name);
            types.assigned.insert(changed_items(last));
        }
        if let Some((object, name)) = set_by_node(node, code) {
            mark(types, node, object, name, code);
        }
        let field = |name| node.child_by_field_name(name).map(text);
        // `x.__dict__ = ..` and `x.__dict__[key] = ..`
        let set = field("value").unwrap_or_else(|| text(node));
        if let Some(object) = object_of_dict(&set).filter(|_| is_target) {
            mark(types, node, object, ALL_ATTRIBUTES.to_string(), code);
        }
        let (true, Some(object), Some(name)) = (is_target, field("object"), field("attribute"))
        else {
            continue;
        };
        match own_class(node, code).and_then(|class| types.classes.get_mut(class)) {
            Some(class) if object == "self" || object == "cls" => {
                mark_own(class, node, name, code);
            }
            _ => {
                types.assigned.insert(name);
            }
        }
    }
}

/// The object whose items `node` changes, or gives a second name.
fn changed_by<'t>(node: Node<'t>, is_target: bool, code: &str) -> Option<Node<'t>> {
    let is_deleted = || Some(node.parent()?.kind() == "delete_statement");
    match node.kind() {
        "subscript" if is_target || is_deleted()? => node.child_by_field_name("value"),
        "assignment" => {
            let right = node.child_by_field_name("right");
            right.filter(|right| matches!(right.kind(), "identifier" | "attribute"))
        }
        "call" => {
            let function = node.child_by_field_name("function")?;
            let is_change = matches!(
                &code[function.child_by_field_name("attribute")?.byte_range()],
                "clear" | "pop" | "popitem" | "setdefault" | "update" | "__setitem__"
            );
            function.child_by_field_name("object").filter(|_| is_change)
        }
        _ => None,
    }
}

/// Marks the variables that `node` binds.
fn mark_names(types: &mut DeclaredTypes, node: Node, is_target: bool, code: &str) {
    let text = |node: Node| code[node.byte_range()].to_string();
    let names = names_of_module(node).into_iter().map(text);
    (types.assigned).extend(names.map(|name| of_module(&name)));
    if matches!(node.kind(), "global_statement" | "nonlocal_statement") {
        let names = named_operands(node).into_iter().map(text);
        types.assigned.extend(names.map(|name| rebound(&name)));
    }
    if is_target && node.kind() == "identifier" && is_unread(node) {
        types.assigned.insert(rebound(&text(node)));
        if above_any(node, &KINDS).is_none() {
            types.assigned.insert(of_module(&text(node)));
        }
    }
}

/// The names that `node`, a `global` or an import or class outside of functions and classes, gives
/// the module.
fn names_of_module(node: Node) -> Vec<Node> {
    if node.kind() == "global_statement" {
        return named_operands(node);
    }
    let is_import = matches!(node.kind(), "import_statement" | "import_from_statement");
    if !is_import && node.kind() != "class_definition" || above_any(node, &KINDS).is_some() {
        return vec![];
    }
    let mut cursor = node.walk();
    let names = node.children_by_field_name("name", &mut cursor);
    names
        .map(|name| name.child_by_field_name("alias").unwrap_or(name))
        .collect()
}

/// Marks the attribute `name` of `object` that `node` sets.
fn mark(types: &mut DeclaredTypes, node: Node, object: &str, name: String, code: &str) {
    let class = own_class(node, code).and_then(|class| types.classes.get_mut(class));
    match class {
        Some(class) if object == "self" || object == "cls" => class.unread.insert(name),
        _ if name == ALL_ATTRIBUTES => {
            let last = object.rsplit('.').next().unwrap_or(object);
            types.assigned.insert(rebound(object));
            types.assigned.insert(last.to_string())
        }
        _ => types.assigned.insert(name),
    };
}

/// Is the variable `target` bound in an expression, or by the module in a statement that is not
/// parsed?
fn is_unread(target: Node) -> bool {
    let parent = target.parent();
    let is_walrus = parent.is_some_and(|p| p.kind() == "named_expression");
    const AROUND: [&str; 5] = [
        "function_definition",
        "class_definition",
        "for_statement",
        "while_statement",
        "match_statement",
    ];
    let around = above_any(target, &AROUND);
    let is_in_loop = around.is_some_and(|n| !n.kind().ends_with("definition"));
    is_walrus || is_in_loop && above(target, "function_definition").is_none()
}

fn set_by_node<'c>(node: Node, code: &'c str) -> Option<(&'c str, String)> {
    let text = |node: Node| &code[node.byte_range()];
    let function = text(node.child_by_field_name("function")?);
    let arguments = named_operands(node.child_by_field_name("arguments")?);
    let arguments: Vec<_> = arguments.into_iter().map(text).collect();
    set_by_call(function, &arguments)
}

/// The object and the attribute that `setattr(object, "name", value)`,
/// `object.__dict__.update(..)` or `vars(object).update(..)` sets: the function of the call and its
/// arguments.
pub fn set_by_call<'c>(function: &'c str, arguments: &[&'c str]) -> Option<(&'c str, String)> {
    if let Some(object) = function.strip_suffix(".update").and_then(object_of_dict) {
        return Some((object, ALL_ATTRIBUTES.to_string()));
    }
    let (object, name) = match (function, arguments) {
        ("setattr" | "object.__setattr__", [object, name, _]) => (*object, name),
        ("super().__setattr__", [name, _]) => ("self", name),
        _ => return None,
    };
    let name = unquote(name);
    Some((object, name.unwrap_or(ALL_ATTRIBUTES).to_string()))
}

/// `x` of `x.__dict__` and `vars(x)`.
fn object_of_dict(written: &str) -> Option<&str> {
    let vars = || written.strip_prefix("vars(")?.strip_suffix(')');
    written.strip_suffix(".__dict__").or_else(vars)
}

fn mark_own(class: &mut DeclaredClass, target: Node, name: String, code: &str) {
    let object = target.child_by_field_name("object");
    let is_self = object.is_some_and(|object| &code[object.byte_range()] == "self");
    // `self.x, y = ..` binds each target alone, if all are plain.
    let is_target = |n: &Node| {
        let object = n.child_by_field_name("object");
        n.kind() == "identifier"
            || n.kind() == "attribute" && object.is_some_and(|o| &code[o.byte_range()] == "self")
    };
    let pattern = target
        .parent()
        .filter(|p| matches!(p.kind(), "pattern_list" | "tuple_pattern"))
        .filter(|pattern| named_operands(*pattern).iter().all(is_target));
    let target = pattern.unwrap_or(target);
    let is_read = target.parent().is_some_and(|assignment| {
        // `a = self.x = value`: one assignment is the value of the other.
        let around = std::iter::successors(Some(assignment), Node::parent);
        let mut around = around.skip_while(|n| n.kind().ends_with("assignment"));
        assignment.child_by_field_name("left") == Some(target)
            && around
                .next()
                .is_some_and(|n| n.kind() == "expression_statement")
    });
    if !(is_self && is_read && is_in_method(target)) || name == ALL_ATTRIBUTES {
        class.unread.insert(name);
    }
}

/// Is the function around `node` a method itself, not one inside it?
fn is_in_method(node: Node) -> bool {
    let function = above(node, "function_definition");
    let around = function.and_then(|function| above_any(function, &KINDS));
    around.is_some_and(|around| around.kind() == "class_definition")
}

const KINDS: [&str; 2] = ["function_definition", "class_definition"];

fn above<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    above_any(node, &[kind])
}

fn above_any<'t>(node: Node<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut parent = node.parent();
    while let Some(node) = parent.filter(|p| !kinds.contains(&p.kind())) {
        parent = node.parent();
    }
    parent
}

fn own_class<'c>(node: Node, code: &'c str) -> Option<&'c str> {
    let name = above(node, "class_definition")?.child_by_field_name("name")?;
    Some(&code[name.byte_range()])
}
