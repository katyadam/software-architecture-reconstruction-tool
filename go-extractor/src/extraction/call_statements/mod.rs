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
    block_scopes::{declared, is_scope},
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
        hidden: Vec::new(),
        found: call_statements,
    };
    // A stack, not recursion: function bodies nest deeply.
    let mut pending = vec![Step::Visit(function)];
    while let Some(step) = pending.pop() {
        match step {
            Step::Visit(node) => calls.visit(node, &mut pending),
            Step::Assign(node, pairs) => calls.assign(node, pairs),
            Step::Call(node) => calls.call(node),
            Step::Send(node) => calls.send(node),
            Step::Restore(before) => calls.restore(before),
        }
    }
}

enum Step<'t> {
    Visit(Node<'t>),
    Assign(Node<'t>, Vec<(String, Node<'t>)>),
    Call(Node<'t>),
    Send(Node<'t>),
    /// The end of a block, with the number of names that were hidden before it.
    Restore(usize),
}

/// The calls found so far, with the values that names have at this place.
struct Calls<'a> {
    code: &'a str,
    callable: &'a Callable,
    function_span: Option<SourceSpan>,
    scope: HashMap<String, String>,
    /// The values that names had before a block declared them again.
    hidden: Vec<(String, Option<String>)>,
    found: &'a mut Vec<ParsedCallStatement>,
}

impl<'a> Calls<'a> {
    /// Puts the steps for `node` on the stack, the last one first.
    fn visit<'t>(&mut self, node: Node<'t>, pending: &mut Vec<Step<'t>>)
    where
        'a: 't,
    {
        if is_scope(node) {
            pending.push(Step::Restore(self.hidden.len()));
        }
        match node.kind() {
            "parameter_declaration" if takes_its_name(node, self.code) => {}
            "short_var_declaration" | "assignment_statement" | "var_spec" | "const_spec" => {
                let text = |name| node_text(name, self.code).to_string();
                let pairs = match node.kind() {
                    "var_spec" | "const_spec" => {
                        let names = declared(node).into_iter();
                        names.filter_map(|(n, v)| Some((text(n), v?))).collect()
                    }
                    _ => assignment_pairs(node, self.code),
                };
                pending.push(Step::Assign(node, pairs.clone()));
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
            "range_clause" => {
                self.declare(node);
                self.range(node);
            }
            _ => {
                self.declare(node);
                if is_topic_writer(node, self.code) {
                    self.writer(node);
                }
                visit_children(node, pending);
            }
        }
    }

    fn assign(&mut self, node: Node, pairs: Vec<(String, Node)>) {
        for (name, value) in pairs {
            let resolved = assigned_value(value, self.code, &self.scope);
            // Do not turn assignments such as `r.Body = wrap(r.Body)` into
            // recursive scope bindings. `:=` makes another variable.
            let is_new = node.kind() != "assignment_statement";
            let is_text = is_new && unquote(&resolved).is_some();
            if is_text || !references_binding(value, self.code, &name) {
                let before = self.scope.insert(name.clone(), resolved);
                self.hidden.extend(is_new.then_some((name, before)));
            }
        }
        self.declare(node);
    }

    /// Binds the names that `node` declares without a value to themselves, which hides others.
    fn declare(&mut self, node: Node) {
        let names = declared(node).into_iter().filter(|(_, v)| v.is_none());
        let names = names.map(|(name, _)| node_text(name, self.code).to_string());
        for name in names {
            let before = self.scope.insert(name.clone(), name.clone());
            self.hidden.push((name, before));
        }
    }

    fn restore(&mut self, before: usize) {
        for (name, value) in self.hidden.drain(before..).rev() {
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

/// `go func(url string) { .. }(url)`: the parameters keep the values from outside.
fn takes_its_name(parameter: Node, code: &str) -> bool {
    let literal = parameter.parent().and_then(|list| list.parent());
    let call = literal.and_then(|literal| literal.parent());
    let arguments = call.and_then(|call| call.child_by_field_name("arguments"));
    let arguments = arguments.map_or(Vec::new(), operands);
    let is_argument = |name| {
        arguments
            .iter()
            .any(|a| node_text(*a, code) == node_text(name, code))
    };
    parameter.kind() == "parameter_declaration"
        && declared(parameter)
            .iter()
            .any(|(name, _)| is_argument(*name))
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
