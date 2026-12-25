//! Functions and module bodies: their parameters, statements and nested functions.

use std::collections::HashSet;

use models::{
    Parameter,
    ir::ast::{CallableAst, NestedRef},
};
use tree_sitter::Node;

use super::parse_block;
use crate::{
    error::ParseError,
    python::matcher::python_convert_full_header_to_mangled_name,
    strings,
    util::{named_operands, node_field_text, node_text},
};

pub(crate) fn find_function_nodes(root: Node) -> Vec<Node> {
    let mut functions = Vec::new();
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        if child.kind() == "function_definition" {
            functions.push(child);
        }
        functions.extend(find_function_nodes(child));
    }
    functions
}

/// Parse the module-level statements of a Python file as a `CallableAst`.
///
/// Reuses [`parse_block`], which silently ignores statement kinds it does not
/// recognise (class/function definitions, imports, etc.), so the resulting AST
/// contains only the assignment/declaration/if/try/return nodes the symbolic
/// evaluator understands.
pub fn parse_python_module_body(root: Node, source: &str) -> CallableAst {
    let mut scope_vars = HashSet::new();
    let statements = parse_block(root, source, &mut scope_vars).unwrap_or_default();
    CallableAst {
        statements,
        nested: vec![],
        start: 0,
    }
}

pub(crate) fn parse_python_function(node: Node, code: &str) -> Result<CallableAst, ParseError> {
    let params_node = node
        .child_by_field_name("parameters")
        .ok_or(ParseError::FieldNotFound("parameters".to_string()))?;

    let params = parse_callable_parameters(params_node, code);

    let body_node = node
        .child_by_field_name("body")
        .ok_or(ParseError::FieldNotFound("body".to_string()))?;

    let mut declared_vars = HashSet::new();
    for param in &params {
        declared_vars.insert(param.name.clone());
    }

    let body = parse_block(body_node, code, &mut declared_vars)?;
    let nested = collect_nested_refs(body_node, code, &declared_vars);

    Ok(CallableAst {
        statements: body,
        nested,
        start: node.start_byte() as u32,
    })
}

pub(crate) fn parse_callable_parameters(node: Node, source: &str) -> Vec<Parameter> {
    let mut params = Vec::new();
    let mut cursor = node.walk();

    for param in node.named_children(&mut cursor) {
        let name: String;
        let mut datatype = None;
        let mut initial_value = None;

        match param.kind() {
            "identifier" => {
                name = match node_text(param, source) {
                    Ok(n) => n,
                    Err(_) => continue,
                };
            }
            "typed_parameter" => {
                let name_node = match param.child(0) {
                    Some(n) => n,
                    None => continue,
                };
                name = match node_text(name_node, source) {
                    Ok(n) => n,
                    Err(_) => continue,
                };
                datatype = node_field_text(param, "type", source).ok();
            }
            "default_parameter" => {
                name = match node_field_text(param, "name", source) {
                    Ok(n) => n,
                    Err(_) => continue,
                };
                initial_value = node_field_text(param, "value", source).ok();
            }
            _ => continue,
        }
        params.push(Parameter {
            name,
            datatype,
            initial_value,
        });
    }
    params
}

/// Walk `node` (a function body block) and collect `NestedRef`s for every
/// `function_definition` or `decorated_definition` found as a direct or
/// indirect child, but NOT descending into those inner functions themselves.
/// `outer_vars` is the set of names declared in the enclosing function's scope;
/// it becomes the `captured` list on each `NestedRef`.
fn collect_nested_refs(node: Node, source: &str, outer_vars: &HashSet<String>) -> Vec<NestedRef> {
    let mut nested = Vec::new();
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "function_definition" => {
                if let Some(nr) = make_nested_ref(child, source, outer_vars) {
                    nested.push(nr);
                }
            }
            "decorated_definition" => {
                if let Some(func_node) = child.child_by_field_name("definition")
                    && func_node.kind() == "function_definition"
                    && let Some(nr) = make_nested_ref(func_node, source, outer_vars)
                {
                    nested.push(nr);
                }
            }
            _ => {
                nested.extend(collect_nested_refs(child, source, outer_vars));
            }
        }
    }
    nested
}

/// Build a `NestedRef` for a single `function_definition` node.
fn make_nested_ref(
    func_node: Node,
    source: &str,
    outer_vars: &HashSet<String>,
) -> Option<NestedRef> {
    let name = func_node
        .child_by_field_name("name")
        .and_then(|n| n.utf8_text(source.as_bytes()).ok())?;
    let params = func_node
        .child_by_field_name("parameters")
        .and_then(|n| n.utf8_text(source.as_bytes()).ok())
        .unwrap_or("()");
    let return_type = func_node
        .child_by_field_name("return_type")
        .and_then(|n| n.utf8_text(source.as_bytes()).ok())
        .unwrap_or("Any");

    let full_header = format!("{}{} -> {}", name, params, return_type);
    let key = python_convert_full_header_to_mangled_name(&full_header);

    let func_text = func_node.utf8_text(source.as_bytes()).unwrap_or("");
    let hash = strings::hash_text(func_text);

    Some(NestedRef {
        key,
        hash,
        start: func_node.start_byte() as u32,
        captured: outer_vars
            .iter()
            .filter(|name| !is_global(func_node, name, source))
            .cloned()
            .collect(),
    })
}

/// Does `function` declare `name` as `global`?
fn is_global(function: Node, name: &str, source: &str) -> bool {
    let mut pending = vec![function];
    while let Some(node) = pending.pop() {
        let operands = named_operands(node);
        let is_name = |n: &Node| &source[n.byte_range()] == name;
        if node.kind() == "global_statement" && operands.iter().any(is_name) {
            return true;
        }
        pending.extend(operands);
    }
    false
}
