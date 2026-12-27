//! Arguments that a call gets from a list, `fetch(*args)`, and the calls that an executor makes,
//! `pool.submit(fetch, url)` and `pool.map(fetch, urls)`.

use models::CallStatement;
use statix::util::named_operands;
use tree_sitter::Node;

use super::extractor::argument;
use crate::extraction::common::node_text;

/// Longest list whose elements are read.
const MAX_ELEMENTS: usize = 32;

/// The operands of `args`, an `argument_list`, with the elements of `*list` in its place.
pub(super) fn operands<'t>(args: Node<'t>, code: &str) -> Vec<Node<'t>> {
    let operands = named_operands(args).into_iter();
    let operands = operands.flat_map(|operand| {
        let list = operand
            .named_child(0)
            .filter(|_| operand.kind() == "list_splat");
        let elements = list.and_then(|list| elements(list, code));
        elements.unwrap_or_else(|| vec![operand])
    });
    operands.collect()
}

/// The calls that `call` of an executor with these `operands` makes. What the name of a function
/// stands for is told where the calls are read.
pub(super) fn calls_made(
    call: &CallStatement,
    operands: &[Node],
    code: &str,
) -> Vec<CallStatement> {
    let function = call.function_name.as_str();
    let is_submit = function.ends_with(".submit");
    let is_map = function == "map" || function.ends_with(".map");
    let Some((run, rest)) = operands.split_first().filter(|_| is_submit || is_map) else {
        return vec![];
    };
    if !can_be_function(*run, code) {
        return vec![];
    }
    let arguments = match rest {
        [_, ..] if is_submit => {
            vec![rest.iter().map(|node| argument(*node, code)).collect()]
        }
        // With a second list each call gets an element of both.
        [list, options @ ..]
            if is_map && options.iter().all(|o| o.kind() == "keyword_argument") =>
        {
            let elements = elements(*list, code).unwrap_or_default().into_iter();
            elements.map(|node| vec![argument(node, code)]).collect()
        }
        _ => vec![],
    };
    let name = node_text(*run, code);
    let calls = arguments.into_iter().map(|arguments| CallStatement {
        function_name: name.to_string(),
        arguments,
        is_self_invoke: name.starts_with("self"),
        ..call.clone()
    });
    calls.collect()
}

/// Is `run` a name, a method of the own object or a part of an import? A method of any other object
/// can be that of a dictionary.
fn can_be_function(run: Node, code: &str) -> bool {
    let Some(object) = run.child_by_field_name("object") else {
        return run.kind() == "identifier";
    };
    let object = node_text(object, code);
    let root = object.split('.').next().unwrap_or(object);
    matches!(object, "self" | "cls") || is_imported(root, run, code)
}

fn is_imported(name: &str, place: Node, code: &str) -> bool {
    let mut pending: Vec<_> = module_around(place).into_iter().collect();
    while let Some(node) = pending.pop() {
        if !matches!(node.kind(), "import_statement" | "import_from_statement") {
            pending.extend(named_operands(node));
            continue;
        }
        let mut cursor = node.walk();
        let mut names = node.children_by_field_name("name", &mut cursor);
        if names.any(|n| {
            let given = node_text(n.child_by_field_name("alias").unwrap_or(n), code);
            given.split('.').next() == Some(name)
        }) {
            return true;
        }
    }
    false
}

fn module_around(node: Node) -> Option<Node> {
    std::iter::successors(Some(node), Node::parent).last()
}

/// The elements of `list`, a literal or a variable that is nothing else.
fn elements<'t>(list: Node<'t>, code: &str) -> Option<Vec<Node<'t>>> {
    let list = match list.kind() {
        "identifier" => only_value(list, code)?,
        _ => list,
    };
    let elements = matches!(list.kind(), "list" | "tuple").then(|| named_operands(list))?;
    let is_known =
        elements.len() <= MAX_ELEMENTS && elements.iter().all(|e| e.kind() != "list_splat");
    is_known.then_some(elements)
}

/// The value of the variable `name`, if the function around it, or else the module, sets it once
/// and does nothing with it but to read it or to pass it on.
// ponytail: a function that gets the list can change it; that needs a look at what it does.
fn only_value<'t>(name: Node<'t>, code: &str) -> Option<Node<'t>> {
    let mut around = std::iter::successors(name.parent(), Node::parent);
    let function = around.find(|n| n.kind() == "function_definition");
    let own = match function {
        Some(function) => value_in(function, name, code)?,
        None => None,
    };
    let module = module_around(name)?;
    let value = match own {
        Some(own) => own,
        None => value_in(module, name, code)??,
    };
    let is_before = function.is_some() && own.is_none() || value.start_byte() < name.start_byte();
    // The names in the list are read where the call is.
    let is_same = !is_bound_after(value, function.unwrap_or(module), code);
    (is_before && is_same).then_some(value)
}

/// Does `scope` bind one of the names in `list` after it? One before the list can be in the way
/// only if that is outside of `scope`.
fn is_bound_after(list: Node, scope: Node, code: &str) -> bool {
    let names: Vec<_> = identifiers(list).map(|n| node_text(n, code)).collect();
    let is_inside = scope.byte_range().contains(&list.start_byte());
    let is_bound = |node: &Node| {
        let Some(parent) = node.parent() else {
            return false;
        };
        let is_target = parent.child_by_field_name("left") == Some(*node)
            || parent.kind().ends_with("pattern")
            || parent.kind() == "pattern_list"
            || parent.kind().ends_with("parameter")
            || parent.kind() == "parameters";
        is_target && !(is_inside && node.start_byte() < list.start_byte())
    };
    !names.is_empty()
        && identifiers(scope).any(|n| is_bound(&n) && names.contains(&node_text(n, code)))
}

fn identifiers<'t>(node: Node<'t>) -> impl Iterator<Item = Node<'t>> {
    let mut pending = vec![node];
    let nodes = std::iter::from_fn(move || {
        let node = pending.pop()?;
        pending.extend(named_operands(node));
        Some(node)
    });
    nodes.filter(|node| node.kind() == "identifier")
}

/// The value that `scope` gives the variable `name`, if it does. `None` if that is not sure.
fn value_in<'t>(scope: Node<'t>, name: Node, code: &str) -> Option<Option<Node<'t>>> {
    let mut value = None;
    let mut pending = vec![scope];
    while let Some(node) = pending.pop() {
        if node != scope && matches!(node.kind(), "function_definition" | "class_definition") {
            // One that it sets there is another variable.
            value_in(node, name, code)?;
            continue;
        }
        pending.extend(named_operands(node));
        if node.kind() != "identifier" || node_text(node, code) != node_text(name, code) {
            continue;
        }
        let parent = node.parent()?;
        let is = |field: &str| parent.child_by_field_name(field) == Some(node);
        match parent.kind() {
            "assignment" if is("left") && value.is_none() => {
                value = Some(parent.child_by_field_name("right")?);
            }
            "list_splat" | "argument_list" => {}
            "for_statement" | "for_in_clause" if is("right") => {}
            // Not the variable.
            "attribute" if is("attribute") => {}
            "keyword_argument" if is("name") => {}
            _ => return None,
        }
    }
    Some(value)
}
