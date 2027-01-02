//! The calls of a function body in source order, with evaluated arguments. A call has one entry
//! for each value that its arguments can have there.

mod appended_values;
mod branches;
mod paths;
mod tables;

use std::collections::{HashMap, HashSet};

use models::{
    Argument, Assignment, AssignmentKey, CallStatement, Callable, Namespace, ParsedCallStatement,
    Scope, source_code::SourceSpan,
};
use statix::{strings::normalize_whitespace, util::node_text_without_comments};
use tree_sitter::Node;

use super::project_types::bindings::router_holder;
use super::{
    block_scopes::{assigned_pairs, declared, is_scope, takes_its_name},
    shared::{evaluate_expression_node, first_operand, node_text, operands},
    source_form::{is_literal_node, source_bindings},
    struct_types::assigned_names,
};
pub(super) use appended_values::operator;
use appended_values::{forget, unset, value_after};
use branches::{assigning, branches, is_loop, leave};
use paths::{Path, To, Values};

/// Around the name of a parameter, where its value would stand.
pub(super) const MARK: char = '\u{2}';

/// The calls of `function`: a function, a method or a package variable with its value.
/// `is_marked`: with marks around the names of its parameters that are texts.
pub(super) fn collect_call_statements(
    (function, is_marked): (Node, bool),
    code: &str,
    callable: &Callable,
    assignments: &HashMap<AssignmentKey, Assignment>,
    call_statements: &mut Vec<ParsedCallStatement>,
) {
    let parameters = function.child_by_field_name("parameters");
    let mut calls = Calls {
        code,
        marked: parameters.filter(|_| is_marked).map(|list| list.id()),
        callable,
        assignments,
        function_span: Some(span(function)),
        values: Values::new(source_bindings(assignments, &Scope::Global)),
        assigning: assigning(function, code),
        is_again: false,
        first: call_statements.len(),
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
            Step::Leave(node) => calls.leave(node),
            Step::Fork(node) => calls.values.fork(node.id(), is_loop(node)),
            Step::BeginBranch => calls.values.begin_branch(),
            Step::EndBranch(to) => calls.values.end_branch(to),
            Step::Again(body) => calls.again(body, &mut pending),
            Step::Done => calls.is_again = false,
            Step::Join(is_exhaustive) => calls.values.join(is_exhaustive),
            Step::Close => calls.values.close(),
        }
    }
}

enum Step<'t> {
    Visit(Node<'t>),
    Assign(Node<'t>, Vec<(String, Node<'t>)>),
    Call(Node<'t>),
    Send(Node<'t>),
    /// The node can end the branch it is in.
    Leave(Node<'t>),
    Fork(Node<'t>),
    BeginBranch,
    EndBranch(To),
    /// The next run of a loop with this body.
    Again(Node<'t>),
    /// The end of that run.
    Done,
    /// The end of the branches; does one of them always run?
    Join(bool),
    /// The end of a block.
    Close,
}

/// The calls found so far, with the values that names have at this place.
struct Calls<'a> {
    code: &'a str,
    /// The list of the parameters that get marks.
    marked: Option<usize>,
    callable: &'a Callable,
    assignments: &'a HashMap<AssignmentKey, Assignment>,
    function_span: Option<SourceSpan>,
    values: Values,
    /// The statements whose branches assign variables.
    assigning: HashSet<usize>,
    /// In the second run of a loop.
    is_again: bool,
    /// Index of the first call of this function.
    first: usize,
    found: &'a mut Vec<ParsedCallStatement>,
}

impl<'a> Calls<'a> {
    /// Puts the steps for `node` on the stack, the last one first.
    fn visit<'t>(&mut self, node: Node<'t>, pending: &mut Vec<Step<'t>>)
    where
        'a: 't,
    {
        if is_scope(node) {
            pending.push(Step::Close);
            self.values.open();
        }
        match node.kind() {
            "parameter_declaration" if takes_its_name(node, self.code) => {}
            "short_var_declaration" | "assignment_statement" | "var_spec" | "const_spec" => {
                let pairs = assigned_pairs(node, self.code);
                pending.push(Step::Assign(node, pairs.clone()));
                pending.extend(pairs.into_iter().rev().map(|(_, value)| Step::Visit(value)));
            }
            "call_expression" => {
                pending.extend([Step::Leave(node), Step::Call(node)]);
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
            "return_statement"
            | "break_statement"
            | "continue_statement"
            | "fallthrough_statement" => {
                pending.push(Step::Leave(node));
                visit_children(node, pending);
            }
            _ => {
                if matches!(node.kind(), "unary_expression" | "receive_statement") {
                    forget(self.values.paths_mut(), assigned_names(node, self.code));
                }
                self.declare(node);
                if is_topic_writer(node, self.code) {
                    self.writer(node);
                }
                match self.assigning.contains(&node.id()) {
                    true => visit_branches(node, pending),
                    false => visit_children(node, pending),
                }
            }
        }
    }

    fn leave(&mut self, node: Node) {
        if self.values.has_forks()
            && let Some(leave) = leave(node, self.code)
        {
            self.values.leave(leave.target, leave.to, leave.branching);
        }
    }

    // ponytail: one more run, not for each loop in it, or nested loops double the time.
    fn again<'t>(&mut self, body: Node<'t>, pending: &mut Vec<Step<'t>>) {
        if !self.is_again && self.values.begin_next_run() {
            self.is_again = true;
            pending.extend([Step::Done, Step::EndBranch(To::NextBody), Step::Visit(body)]);
        }
    }

    fn assign(&mut self, node: Node, pairs: Vec<(String, Node)>) {
        // `_, key = split(key)`: what was known of `key` can have changed.
        let side = |name| node.child_by_field_name(name).map(operands);
        let left = side("left").filter(|_| node.kind() == "assignment_statement");
        let given = side("right").unwrap_or_default().len();
        let others = left.into_iter().flatten().skip(given);
        let others = others.map(|name| node_text(name, self.code).to_string());
        forget(self.values.paths_mut(), others);
        for (name, value) in pairs {
            let is_new = node.kind() != "assignment_statement";
            let is_repeated = !is_new && self.values.is_from_outside_loop(&name);
            for path in self.values.paths_mut() {
                let place = (name.as_str(), self.code);
                match value_after(path, (node, value), place, is_repeated) {
                    Some(value) if is_new => path.declare(name.clone(), value),
                    Some(value) => drop(path.scope.insert(name.clone(), value)),
                    None => {}
                }
            }
        }
        self.declare(node);
    }

    /// Binds the names that `node` declares without a value to themselves, which hides others.
    fn declare(&mut self, node: Node) {
        let datatype = node.child_by_field_name("type");
        let is_text = datatype.is_some_and(|datatype| node_text(datatype, self.code) == "string");
        let list = node.parent().map(|list| list.id()).filter(|_| is_text);
        let (is_text, kind) = (is_text && node.kind() == "var_spec", node.kind());
        let is_marked = list.is_some() && list == self.marked && kind == "parameter_declaration";
        for (name, _) in declared(node).into_iter().filter(|(_, v)| v.is_none()) {
            let name = node_text(name, self.code);
            for path in self.values.paths_mut() {
                let marked = is_marked.then(|| format!("\"{MARK}{name}{MARK}\""));
                path.declare(name.to_string(), marked.unwrap_or(name.to_string()));
                if is_text {
                    path.declare(unset(name), String::new());
                }
            }
        }
    }

    /// Adds the call that `make` gives for each path, the one of the latest path first.
    fn add(&mut self, make: impl Fn(&Self, &HashMap<String, String>) -> ParsedCallStatement) {
        let first = match self.is_again {
            true => self.first,
            false => self.found.len(),
        };
        for at in (0..self.values.paths().len()).rev() {
            let Path { scope, .. } = &self.values.paths()[at];
            let call = make(self, scope);
            let is_same = |c: &ParsedCallStatement| c.call_span == call.call_span && *c == call;
            if !self.found[first..].iter().any(is_same) {
                self.found.push(call);
            }
        }
    }

    fn call(&mut self, node: Node) {
        let Some(function) = node.child_by_field_name("function") else {
            return;
        };
        let arguments = node.child_by_field_name("arguments");
        self.add(|calls, scope| ParsedCallStatement {
            raw_arguments: raw_arguments(arguments, calls.code),
            literal_arguments: literal_arguments(arguments, calls.code, scope),
            metadata: call_metadata(
                node_text(function, calls.code),
                parse_arguments(arguments, calls.code, scope),
                calls.callable,
            ),
            call_span: span(node),
            function_span: calls.function_span.clone(),
            assigned_to: router_holder(node, calls.code),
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
        let name = node_text(function, self.code);
        self.add(|calls, scope| {
            let value = Argument {
                assigned_variable: "".to_string(),
                value: evaluate_expression_node(argument, calls.code, scope),
                datatype: None,
            };
            ParsedCallStatement {
                raw_arguments: vec![normalize_whitespace(node_text(argument, calls.code))],
                literal_arguments: vec![is_literal_node(argument, calls.code, scope)],
                metadata: call_metadata(name, vec![value], calls.callable),
                call_span: span(node),
                function_span: calls.function_span.clone(),
                assigned_to: None,
            }
        });
    }
}

fn visit_children<'t>(node: Node<'t>, pending: &mut Vec<Step<'t>>) {
    let children: Vec<Node> = node.named_children(&mut node.walk()).collect();
    pending.extend(children.into_iter().rev().map(Step::Visit));
}

/// The branches of `node` after its other children.
fn visit_branches<'t>(node: Node<'t>, pending: &mut Vec<Step<'t>>) {
    let Some(branches) = branches(node) else {
        return visit_children(node, pending);
    };
    let mut steps: Vec<Step> = operands(node)
        .into_iter()
        .filter(|child| !branches.bodies.contains(child))
        .map(Step::Visit)
        .collect();
    steps.push(Step::Fork(node));
    for body in branches.bodies {
        steps.extend([Step::BeginBranch, Step::Visit(body)]);
        match is_loop(node) {
            true => steps.extend([Step::EndBranch(To::NextBody), Step::Again(body)]),
            false => steps.push(Step::EndBranch(To::Behind)),
        }
    }
    steps.push(Step::Join(branches.is_exhaustive));
    pending.extend(steps.into_iter().rev());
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
