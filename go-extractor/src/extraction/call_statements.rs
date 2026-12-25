//! The calls of a function body in source order, with evaluated arguments.

use std::collections::HashMap;

use models::{
    Argument, Assignment, AssignmentKey, CallStatement, Callable, Namespace, ParsedCallStatement,
    Scope, source_code::SourceSpan,
};
use statix::{strings::normalize_whitespace, util::node_text_without_comments};
use tree_sitter::Node;

use super::{
    ir::{assignment_pairs, declared_pairs, references_binding},
    shared::{evaluate_expression_node, node_text, operands},
    source_form::{assigned_value, is_literal_node, source_bindings},
};

pub(super) fn collect_call_statements(
    body: Node,
    code: &str,
    callable: &Callable,
    assignments: &HashMap<AssignmentKey, Assignment>,
    hidden: Vec<String>,
    call_statements: &mut Vec<ParsedCallStatement>,
) {
    let function_span = body
        .parent()
        .map(|f| SourceSpan::new(f.start_byte() as u32, f.end_byte() as u32));
    let mut scope = source_bindings(assignments, &Scope::Global);
    scope.extend(hidden.into_iter().map(|name| (name.clone(), name)));
    collect_calls_in_source_order(
        body,
        code,
        callable,
        function_span,
        &mut scope,
        call_statements,
    );
}

fn collect_calls_in_source_order(
    node: Node,
    code: &str,
    callable: &Callable,
    function_span: Option<SourceSpan>,
    scope: &mut HashMap<String, String>,
    call_statements: &mut Vec<ParsedCallStatement>,
) {
    enum TraversalItem<'a> {
        Node(Node<'a>),
        ApplyAssignments(Vec<(String, Node<'a>)>),
        EmitCall(Node<'a>),
        EmitChannelSend(Node<'a>),
    }

    let mut pending = vec![TraversalItem::Node(node)];
    while let Some(item) = pending.pop() {
        match item {
            TraversalItem::ApplyAssignments(pairs) => {
                for (name, value) in pairs {
                    let resolved = assigned_value(value, code, scope);
                    // Do not turn assignments such as `r.Body = wrap(r.Body)` into
                    // recursive scope bindings.
                    if !references_binding(value, code, &name) {
                        scope.insert(name, resolved);
                    }
                }
            }
            TraversalItem::EmitCall(node) => {
                let Some(function_node) = node.child_by_field_name("function") else {
                    continue;
                };
                let arguments = node.child_by_field_name("arguments");
                call_statements.push(ParsedCallStatement {
                    raw_arguments: raw_arguments(arguments, code),
                    literal_arguments: literal_arguments(arguments, code, scope),
                    metadata: CallStatement {
                        function_name: normalize_whitespace(node_text(function_node, code)),
                        arguments: parse_arguments(arguments, code, scope),
                        enclosing_function_name: Some(callable.signature.clone()),
                        enclosing_class_name: match &callable.namespace {
                            Namespace::Class(name) => Some(name.clone()),
                            Namespace::Module(_) => None,
                        },
                        enclosing_function_hash: Some(callable.hash.clone()),
                        is_self_invoke: false,
                        is_super_invoke: false,
                        invoked_on: None,
                        source_span: SourceSpan::default(),
                        is_decorator: false,
                    },
                    call_span: SourceSpan::new(node.start_byte() as u32, node.end_byte() as u32),
                    function_span: function_span.clone(),
                });
            }
            TraversalItem::EmitChannelSend(node) => {
                let Some(channel) = node.child_by_field_name("channel") else {
                    continue;
                };
                let Some(message) = node.child_by_field_name("value") else {
                    continue;
                };
                let channel_function = channel
                    .child_by_field_name("function")
                    .map(|function| node_text(function, code))
                    .unwrap_or_else(|| node_text(channel, code));
                call_statements.push(ParsedCallStatement {
                    raw_arguments: vec![normalize_whitespace(node_text(message, code))],
                    literal_arguments: vec![is_literal_node(message, code, scope)],
                    metadata: CallStatement {
                        function_name: normalize_whitespace(channel_function),
                        arguments: vec![Argument {
                            assigned_variable: "".to_string(),
                            value: evaluate_expression_node(message, code, scope),
                            datatype: None,
                        }],
                        enclosing_function_name: Some(callable.signature.clone()),
                        enclosing_class_name: match &callable.namespace {
                            Namespace::Class(name) => Some(name.clone()),
                            Namespace::Module(_) => None,
                        },
                        enclosing_function_hash: Some(callable.hash.clone()),
                        is_self_invoke: false,
                        is_super_invoke: false,
                        invoked_on: None,
                        source_span: SourceSpan::default(),
                        is_decorator: false,
                    },
                    call_span: SourceSpan::new(node.start_byte() as u32, node.end_byte() as u32),
                    function_span: function_span.clone(),
                });
            }
            TraversalItem::Node(node)
                if matches!(
                    node.kind(),
                    "short_var_declaration" | "assignment_statement" | "var_spec" | "const_spec"
                ) =>
            {
                let pairs = match node.kind() {
                    "var_spec" | "const_spec" => declared_pairs(node, code),
                    _ => assignment_pairs(node, code),
                };
                pending.push(TraversalItem::ApplyAssignments(pairs.clone()));
                for (_, value) in pairs.into_iter().rev() {
                    pending.push(TraversalItem::Node(value));
                }
            }
            TraversalItem::Node(node) if node.kind() == "call_expression" => {
                pending.push(TraversalItem::EmitCall(node));
                if let Some(arguments) = node.child_by_field_name("arguments") {
                    let arguments = arguments
                        .named_children(&mut arguments.walk())
                        .collect::<Vec<_>>();
                    for argument in arguments.into_iter().rev() {
                        pending.push(TraversalItem::Node(argument));
                    }
                }
                // Chained calls: `a.X(..).Y(..)` holds `a.X(..)` in its function.
                if let Some(function) = node.child_by_field_name("function") {
                    pending.push(TraversalItem::Node(function));
                }
            }
            TraversalItem::Node(node) if node.kind() == "send_statement" => {
                pending.push(TraversalItem::EmitChannelSend(node));
                let children = node.named_children(&mut node.walk()).collect::<Vec<_>>();
                for child in children.into_iter().rev() {
                    pending.push(TraversalItem::Node(child));
                }
            }
            TraversalItem::Node(node) if node.kind() == "range_clause" => {
                if let (Some(iterable), Some(binding)) = (
                    node.child_by_field_name("right"),
                    node.child_by_field_name("left"),
                ) && let Some(variable) = binding
                    .named_children(&mut binding.walk())
                    .filter(|child| child.kind() == "identifier")
                    .last()
                {
                    let name = node_text(variable, code).to_string();
                    let value = evaluate_expression_node(iterable, code, scope);
                    scope.insert(name, value);
                }
            }
            TraversalItem::Node(node) => {
                let children = node.named_children(&mut node.walk()).collect::<Vec<_>>();
                for child in children.into_iter().rev() {
                    pending.push(TraversalItem::Node(child));
                }
            }
        }
    }
}

fn raw_arguments(node: Option<Node>, code: &str) -> Vec<String> {
    let Some(node) = node else {
        return Vec::new();
    };
    operands(node)
        .into_iter()
        .map(|arg| normalize_whitespace(&node_text_without_comments(arg, code)))
        .collect()
}

fn literal_arguments(node: Option<Node>, code: &str, scope: &HashMap<String, String>) -> Vec<bool> {
    let Some(node) = node else {
        return Vec::new();
    };
    operands(node)
        .into_iter()
        .map(|arg| is_literal_node(arg, code, scope))
        .collect()
}

fn parse_arguments(
    node: Option<Node>,
    code: &str,
    scope: &HashMap<String, String>,
) -> Vec<Argument> {
    let Some(node) = node else {
        return Vec::new();
    };
    operands(node)
        .into_iter()
        .map(|arg| Argument {
            assigned_variable: "".to_string(),
            value: evaluate_expression_node(arg, code, scope),
            datatype: None,
        })
        .collect()
}
