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
// ponytail: a name in the list has its value at the call, not where the list is made.
fn only_value<'t>(name: Node<'t>, code: &str) -> Option<Node<'t>> {
    let mut around = std::iter::successors(name.parent(), Node::parent);
    let function = around.find(|n| n.kind() == "function_definition");
    if let Some(function) = function {
        let value = value_in(function, name, code)?;
        if value.is_some() {
            return value.filter(|value| value.start_byte() < name.start_byte());
        }
    }
    value_in(module_around(name)?, name, code)?
}

/// The value that `scope` gives the variable `name`, if it does. `None` if that is not sure.
fn value_in<'t>(scope: Node<'t>, name: Node, code: &str) -> Option<Option<Node<'t>>> {
    let mut value = None;
    let mut pending = vec![scope];
    while let Some(node) = pending.pop() {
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
