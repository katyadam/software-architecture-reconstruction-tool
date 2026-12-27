//! The calls of a function body in source order, with evaluated arguments.

use std::collections::HashMap;

use models::{
    Argument, Assignment, AssignmentKey, CallStatement, Callable, Namespace, ParsedCallStatement,
    Scope, source_code::SourceSpan,
};
use statix::{
    strings::{normalize_whitespace, unquote},
    util::node_text_without_comments,
};
use tree_sitter::Node;

use super::{
    block_scopes::{declared, ended_names},
    ir::{assignment_pairs, references_binding},
    shared::{evaluate_expression_node, first_operand, node_text, operands},
    source_form::{assigned_value, is_literal_node, source_bindings},
};

/// The calls of `function`: a function, a method or a package variable with its value.
pub(super) fn collect_call_statements(
    function: Node,
    code: &str,
    callable: &Callable,
    assignments: &HashMap<AssignmentKey, Assignment>,
    call_statements: &mut Vec<ParsedCallStatement>,
) {
    let mut calls = Calls {
        code,
        callable,
        function_span: Some(span(function)),
        scope: source_bindings(assignments, &Scope::Global),
        found: call_statements,
    };
    // A stack, not recursion: function bodies nest deeply.
    let mut pending = vec![Step::Visit(function)];
    while let Some(step) = pending.pop() {
        match step {
            Step::Visit(node) => calls.visit(node, &mut pending),
            Step::Assign(pairs) => calls.assign(pairs),
            Step::Call(node) => calls.call(node),
            Step::Send(node) => calls.send(node),
            Step::Restore(values) => calls.restore(values),
        }
    }
}

enum Step<'t> {
    Visit(Node<'t>),
    Assign(Vec<(String, Node<'t>)>),
    Call(Node<'t>),
    Send(Node<'t>),
    /// The end of a block, with the values from before it.
    Restore(Vec<(String, Option<String>)>),
}

/// The calls found so far, with the values that names have at this place.
struct Calls<'a> {
    code: &'a str,
    callable: &'a Callable,
    function_span: Option<SourceSpan>,
    scope: HashMap<String, String>,
    found: &'a mut Vec<ParsedCallStatement>,
}

impl<'a> Calls<'a> {
    /// Puts the steps for `node` on the stack, the last one first.
    fn visit<'t>(&mut self, node: Node<'t>, pending: &mut Vec<Step<'t>>)
    where
        'a: 't,
    {
        let ended = ended_names(node, self.code).into_iter();
        let before = ended.map(|name| (name.to_string(), self.scope.get(name).cloned()));
        let before: Vec<_> = before.collect();
        if !before.is_empty() {
            pending.push(Step::Restore(before));
        }
        self.declare(node);
        match node.kind() {
            "short_var_declaration" | "assignment_statement" | "var_spec" | "const_spec" => {
                let pairs = match node.kind() {
                    "var_spec" | "const_spec" => declared(node)
                        .into_iter()
                        .filter_map(|(name, value)| {
                            Some((node_text(name, self.code).to_string(), value?))
                        })
                        .collect(),
                    _ => assignment_pairs(node, self.code),
                };
                pending.push(Step::Assign(pairs.clone()));
                pending.extend(pairs.into_iter().rev().map(|(_, value)| Step::Visit(value)));
            }
            "call_expression" => {
                pending.push(Step::Call(node));
                if let Some(arguments) = node.child_by_field_name("arguments") {
                    visit_children(arguments, pending);
                }
                // Chained calls: `a.X(..).Y(..)` holds `a.X(..)` in its function.
                pending.extend(node.child_by_field_name("function").map(Step::Visit));
            }
            "send_statement" => {
                pending.push(Step::Send(node));
                visit_children(node, pending);
            }
            "range_clause" => self.range(node),
            _ => {
                if is_topic_writer(node, self.code) {
                    self.writer(node);
                }
                visit_children(node, pending);
            }
        }
    }

    fn assign(&mut self, pairs: Vec<(String, Node)>) {
        for (name, value) in pairs {
            let resolved = assigned_value(value, self.code, &self.scope);
            // Do not turn assignments such as `r.Body = wrap(r.Body)` into
            // recursive scope bindings.
            let is_text = unquote(&resolved).is_some();
            if is_text || !references_binding(value, self.code, &name) {
                self.scope.insert(name, resolved);
            }
        }
    }

    /// Binds the names that `node` declares without a value to themselves, which hides others.
    fn declare(&mut self, node: Node) {
        for (name, _) in declared(node).iter().filter(|(_, value)| value.is_none()) {
            let value = argument_of(*name).map(|v| assigned_value(v, self.code, &self.scope));
            let name = node_text(*name, self.code).to_string();
            self.scope.insert(name.clone(), value.unwrap_or(name));
        }
    }

    fn restore(&mut self, values: Vec<(String, Option<String>)>) {
        for (name, value) in values {
            match value {
                Some(value) => self.scope.insert(name, value),
                None => self.scope.remove(&name),
            };
        }
    }

    fn range(&mut self, node: Node) {
        let part = |name| node.child_by_field_name(name);
        if let (Some(iterable), Some(binding)) = (part("right"), part("left"))
            && let Some(variable) = binding
                .named_children(&mut binding.walk())
                .filter(|child| child.kind() == "identifier")
                .last()
        {
            let name = node_text(variable, self.code).to_string();
            let value = evaluate_expression_node(iterable, self.code, &self.scope);
            self.scope.insert(name, value);
        }
    }

    fn call(&mut self, node: Node) {
        let Some(function) = node.child_by_field_name("function") else {
            return;
        };
        let arguments = node.child_by_field_name("arguments");
        self.found.push(ParsedCallStatement {
            raw_arguments: raw_arguments(arguments, self.code),
            literal_arguments: literal_arguments(arguments, self.code, &self.scope),
            metadata: call_metadata(
                node_text(function, self.code),
                parse_arguments(arguments, self.code, &self.scope),
                self.callable,
            ),
            call_span: span(node),
            function_span: self.function_span.clone(),
        });
    }

    /// `channel <- message`, as a call of the function that returns the channel.
    fn send(&mut self, node: Node) {
        let part = |name| node.child_by_field_name(name);
        if let (Some(channel), Some(message)) = (part("channel"), part("value")) {
            let function = channel.child_by_field_name("function").unwrap_or(channel);
            self.call_with(function, message, node);
        }
    }

    /// `kafka.Writer{Topic: ..}`, as a call of its type: the topic of a kafka-go writer stands
    /// there.
    fn writer(&mut self, literal: Node) {
        if let Some(datatype) = literal.child_by_field_name("type") {
            self.call_with(datatype, literal, literal);
        }
    }

    /// `node` as a call of `function` with one argument.
    fn call_with(&mut self, function: Node, argument: Node, node: Node) {
        let value = Argument {
            assigned_variable: "".to_string(),
            value: evaluate_expression_node(argument, self.code, &self.scope),
            datatype: None,
        };
        let name = node_text(function, self.code);
        self.found.push(ParsedCallStatement {
            raw_arguments: vec![normalize_whitespace(node_text(argument, self.code))],
            literal_arguments: vec![is_literal_node(argument, self.code, &self.scope)],
            metadata: call_metadata(name, vec![value], self.callable),
            call_span: span(node),
            function_span: self.function_span.clone(),
        });
    }
}

/// The argument for the parameter `name` in `func(url string) { .. }(next())`.
fn argument_of(name: Node) -> Option<Node> {
    let parameters = name.parent()?.parent()?;
    let literal = parameters.parent()?;
    let call = literal
        .parent()
        .filter(|_| literal.kind() == "func_literal")?;
    if call.child_by_field_name("function") != Some(literal) {
        return None;
    }
    let names = operands(parameters).into_iter().flat_map(declared);
    let at = names
        .map(|(name, _)| name)
        .position(|other| other == name)?;
    operands(call.child_by_field_name("arguments")?)
        .get(at)
        .copied()
}

fn visit_children<'t>(node: Node<'t>, pending: &mut Vec<Step<'t>>) {
    let children: Vec<Node> = node.named_children(&mut node.walk()).collect();
    pending.extend(children.into_iter().rev().map(Step::Visit));
}

fn span(node: Node) -> SourceSpan {
    SourceSpan::new(node.start_byte() as u32, node.end_byte() as u32)
}

/// `kafka.Writer{Topic: ..}`
fn is_topic_writer(node: Node, code: &str) -> bool {
    let part = |name| node.child_by_field_name(name);
    node.kind() == "composite_literal"
        && part("type").is_some_and(|datatype| node_text(datatype, code).ends_with(".Writer"))
        && part("body").is_some_and(|body| {
            let keys = operands(body).into_iter().filter_map(first_operand);
            keys.into_iter().any(|key| node_text(key, code) == "Topic")
        })
}

fn call_metadata(name: &str, arguments: Vec<Argument>, callable: &Callable) -> CallStatement {
    CallStatement {
        function_name: normalize_whitespace(name),
        arguments,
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
