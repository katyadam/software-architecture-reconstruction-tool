use std::collections::HashMap;

use models::{
    Argument, Assignment, AssignmentKey, CallStatement, Callable, Namespace, Parameter,
    ParsedCallStatement, ParsedCallable, Scope,
    ir::ast::{CallableAst, Expr, Stmt},
    source_code::SourceSpan,
};
use statix::{
    strings::{hash_text, normalize_whitespace, strip_quotes},
    util::node_text_without_comments,
};
use tree_sitter::Node;

use super::{
    package_constants::{OuterNames, hidden_names, unknown_value},
    shared::{
        evaluate_expression_node, first_operand, is_addition, node_text, operands,
        simple_callable_name, walk_named,
    },
    source_form::{is_literal_node, merged_source_bindings, source_bindings, source_form},
    struct_types::all_assigned_names,
};

pub(super) fn collect_global_assignments(
    root: Node,
    code: &str,
    assignments: &mut HashMap<AssignmentKey, Assignment>,
) {
    for child in root.named_children(&mut root.walk()) {
        match child.kind() {
            "const_declaration" | "var_declaration" => {
                collect_declaration_assignments(child, code, Scope::Global, assignments);
            }
            _ => {}
        }
    }
}

pub(super) fn collect_callable_ir(
    root: Node,
    code: &str,
    file_path: &str,
    callables: &mut Vec<ParsedCallable>,
    call_statements: &mut Vec<ParsedCallStatement>,
    assignments: &mut HashMap<AssignmentKey, Assignment>,
    outer: &OuterNames,
) -> HashMap<String, Callable> {
    let mut callable_lookup = HashMap::new();
    for child in root.named_children(&mut root.walk()) {
        if !matches!(child.kind(), "function_declaration" | "method_declaration") {
            continue;
        }

        let callable = build_callable(child, code, file_path);
        let metadata = callable.metadata.clone();
        register_callable_aliases(&metadata, &mut callable_lookup);

        if let Some(body) = child.child_by_field_name("body") {
            let hidden = hidden_names(child, code, outer);
            let scope = Scope::Function(metadata.signature.clone());
            assignments.extend(hidden.iter().map(|name| unknown_value(&scope, name)));
            collect_local_assignments(body, code, &metadata.signature, assignments);
            collect_call_statements(body, code, &metadata, assignments, hidden, call_statements);
        }

        callables.push(callable);
    }
    callable_lookup
}

fn build_callable(node: Node, code: &str, file_path: &str) -> ParsedCallable {
    let signature = callable_signature(node, code);
    let function_name = node
        .child_by_field_name("name")
        .map(|name| node_text(name, code).to_string())
        .unwrap_or_else(|| signature.clone());
    let body_hash = hash_text(node_text(node, code));
    let namespace = if node.kind() == "method_declaration" {
        Namespace::Class(
            receiver_type(
                node.child_by_field_name("receiver")
                    .map(|receiver| node_text(receiver, code))
                    .unwrap_or_default(),
            )
            .unwrap_or_else(|| file_path.to_string()),
        )
    } else {
        Namespace::Module(file_path.to_string())
    };
    let parameters = node
        .child_by_field_name("parameters")
        .map(|parameters| parse_callable_parameters(parameters, code))
        .unwrap_or_default();
    let return_type = node
        .child_by_field_name("result")
        .map(|result| normalize_whitespace(node_text(result, code)));
    let ast = node
        .child_by_field_name("body")
        .map(|body| parse_callable_body(body, code))
        .unwrap_or_else(empty_callable_ast);

    ParsedCallable {
        metadata: Callable {
            name: function_name,
            signature,
            namespace,
            parameters,
            return_type,
            is_async: false,
            is_constructor: false,
            hash: body_hash,
            file_path: file_path.to_string(),
        },
        ast,
    }
}

fn empty_callable_ast() -> CallableAst {
    CallableAst {
        statements: vec![],
        nested: vec![],
        start: 0,
    }
}

fn parse_callable_parameters(node: Node, code: &str) -> Vec<Parameter> {
    let mut parameters = Vec::new();
    for declaration in node.named_children(&mut node.walk()) {
        if declaration.kind() != "parameter_declaration" {
            continue;
        }
        let datatype = declaration
            .child_by_field_name("type")
            .map(|kind| normalize_whitespace(node_text(kind, code)));
        let type_start = declaration
            .child_by_field_name("type")
            .map(|kind| kind.start_byte())
            .unwrap_or(declaration.end_byte());
        for name in declaration
            .named_children(&mut declaration.walk())
            .filter(|child| child.kind() == "identifier" && child.start_byte() < type_start)
        {
            parameters.push(Parameter {
                name: node_text(name, code).to_string(),
                datatype: datatype.clone(),
                initial_value: None,
            });
        }
    }
    parameters
}

fn parse_callable_body(node: Node, code: &str) -> CallableAst {
    CallableAst {
        statements: parse_statements(node, code),
        nested: vec![],
        start: 0,
    }
}

fn parse_statements(node: Node, code: &str) -> Vec<Stmt> {
    let mut statements = Vec::new();
    for child in node.named_children(&mut node.walk()) {
        match child.kind() {
            "statement_list" => statements.extend(parse_statements(child, code)),
            "short_var_declaration" | "assignment_statement" => {
                for (name, value) in assignment_pairs(child, code) {
                    let value = parse_expression(value, code);
                    if child.kind() == "short_var_declaration" {
                        statements.push(Stmt::Declaration {
                            name,
                            dtype: None,
                            value,
                        });
                    } else {
                        statements.push(Stmt::Assignment { name, value });
                    }
                }
            }
            "return_statement" => {
                let value = first_operand(child)
                    .map(|value| parse_expression(value, code))
                    .unwrap_or(Expr::Empty);
                statements.push(Stmt::Return(value));
            }
            "comment" => {}
            // Not modelled, but the body does more than the other statements say.
            _ => statements.push(Stmt::Empty),
        }
    }
    statements
}

fn parse_expression(node: Node, code: &str) -> Expr {
    match node.kind() {
        "interpreted_string_literal" | "raw_string_literal" => {
            Expr::Literal(strip_quotes(node_text(node, code)).to_string())
        }
        "int_literal" | "float_literal" | "true" | "false" => {
            Expr::Literal(node_text(node, code).to_string())
        }
        "identifier" => Expr::Var(node_text(node, code).to_string()),
        "composite_literal" => parse_composite_literal(node, code),
        "selector_expression" => {
            let Some(object) = node.child_by_field_name("operand") else {
                return Expr::Empty;
            };
            let Some(field) = node.child_by_field_name("field") else {
                return Expr::Empty;
            };
            Expr::Attr {
                object: Box::new(parse_expression(object, code)),
                field: node_text(field, code).to_string(),
            }
        }
        "binary_expression" => {
            let children = operands(node);
            if children.len() == 2 && is_addition(node, code) {
                Expr::Concat(
                    Box::new(parse_expression(children[0], code)),
                    Box::new(parse_expression(children[1], code)),
                )
            } else {
                Expr::Empty
            }
        }
        "parenthesized_expression" | "unary_expression" => first_operand(node)
            .map(|child| parse_expression(child, code))
            .unwrap_or(Expr::Empty),
        "literal_element" => first_operand(node)
            .map(|child| parse_expression(child, code))
            .unwrap_or(Expr::Empty),
        "expression_list" => first_operand(node)
            .map(|child| parse_expression(child, code))
            .unwrap_or(Expr::Empty),
        "index_expression" => {
            let collection = node
                .child_by_field_name("operand")
                .or_else(|| node.named_child(0))
                .map(|child| parse_expression(child, code))
                .unwrap_or(Expr::Empty);
            let index = node
                .child_by_field_name("index")
                .or_else(|| node.named_child(1))
                .map(|child| parse_expression(child, code))
                .unwrap_or(Expr::Empty);
            Expr::Call {
                name: "index".to_string(),
                receiver: Some(Box::new(collection)),
                args: vec![index],
            }
        }
        "call_expression" => parse_call_expression(node, code),
        _ => Expr::Empty,
    }
}

fn parse_call_expression(node: Node, code: &str) -> Expr {
    let Some(function) = node.child_by_field_name("function") else {
        return Expr::Empty;
    };
    let args = node
        .child_by_field_name("arguments")
        .map(|arguments| {
            operands(arguments)
                .into_iter()
                .map(|argument| parse_expression(argument, code))
                .collect()
        })
        .unwrap_or_default();

    if function.kind() == "selector_expression" {
        let receiver = function
            .child_by_field_name("operand")
            .map(|operand| parse_expression(operand, code));
        let name = function
            .child_by_field_name("field")
            .map(|field| node_text(field, code).to_string())
            .unwrap_or_default();
        return Expr::Call {
            name,
            receiver: receiver.map(Box::new),
            args,
        };
    }

    Expr::Call {
        name: node_text(function, code).to_string(),
        receiver: None,
        args,
    }
}

fn parse_composite_literal(node: Node, code: &str) -> Expr {
    let mut type_name = None;
    let mut fields = Vec::new();

    for child in node.named_children(&mut node.walk()) {
        match child.kind() {
            "literal_value" => collect_composite_literal_fields(child, code, &mut fields),
            _ if type_name.is_none() => {
                type_name = Some(normalize_whitespace(node_text(child, code)));
            }
            _ => {}
        }
    }

    Expr::StructLiteral { type_name, fields }
}

fn collect_composite_literal_fields(node: Node, code: &str, fields: &mut Vec<(String, Expr)>) {
    collect_composite_literal_fields_at_depth(node, code, fields, 0);
}

/// Collects nested literal fields while guarding against pathological generated sources.
fn collect_composite_literal_fields_at_depth(
    node: Node,
    code: &str,
    fields: &mut Vec<(String, Expr)>,
    depth: usize,
) {
    if depth >= 32 {
        return;
    }
    for child in node.named_children(&mut node.walk()) {
        if child.kind() == "keyed_element" {
            let mut children = operands(child).into_iter();
            let Some(key) = children.next() else {
                continue;
            };
            let Some(value) = children.next() else {
                continue;
            };
            fields.push((
                normalize_whitespace(node_text(key, code)),
                parse_expression(value, code),
            ));
            continue;
        }

        collect_composite_literal_fields_at_depth(child, code, fields, depth + 1);
    }
}

pub(super) fn callable_signature(node: Node, code: &str) -> String {
    if let Some(body) = node.child_by_field_name("body") {
        return normalize_whitespace(code[node.start_byte()..body.start_byte()].trim());
    }
    normalize_whitespace(node_text(node, code))
}

fn receiver_type(receiver_text: &str) -> Option<String> {
    receiver_text
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .split_whitespace()
        .next_back()
        .map(|value| value.trim_start_matches('*').to_string())
        .filter(|value| !value.is_empty())
}

fn register_callable_aliases(callable: &Callable, lookup: &mut HashMap<String, Callable>) {
    lookup.insert(callable.signature.clone(), callable.clone());
    lookup.insert(callable.name.clone(), callable.clone());
    if let Some(simple) = simple_callable_name(&callable.signature) {
        lookup.insert(simple, callable.clone());
    }
}

fn collect_declaration_assignments(
    node: Node,
    code: &str,
    scope: Scope,
    assignments: &mut HashMap<AssignmentKey, Assignment>,
) {
    for child in node.named_children(&mut node.walk()) {
        match child.kind() {
            "const_spec" | "var_spec" => {
                collect_spec_assignments(child, code, scope.clone(), assignments);
            }
            // `var ( ... )`; a variable without a value, or with a new one later, keeps its name.
            "var_spec_list" => {
                let file = std::iter::successors(Some(node), Node::parent).last();
                let assigned = file.map_or_else(Vec::new, |file| all_assigned_names(file, code));
                for spec in child.named_children(&mut child.walk()) {
                    let name = spec.child_by_field_name("name").map(|n| node_text(n, code));
                    if spec.child_by_field_name("value").is_some()
                        && !name.is_some_and(|name| assigned.iter().any(|a| a == name))
                    {
                        collect_spec_assignments(spec, code, scope.clone(), assignments);
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_spec_assignments(
    spec: Node,
    code: &str,
    scope: Scope,
    assignments: &mut HashMap<AssignmentKey, Assignment>,
) {
    let mut identifiers = Vec::new();
    let mut values = Vec::new();

    for child in spec.named_children(&mut spec.walk()) {
        match child.kind() {
            "identifier" => identifiers.push(child),
            "expression_list" => {
                values.extend(operands(child));
            }
            "interpreted_string_literal"
            | "raw_string_literal"
            | "binary_expression"
            | "call_expression"
            | "composite_literal"
            | "selector_expression"
            | "unary_expression"
            | "parenthesized_expression" => values.push(child),
            _ => {}
        }
    }

    let mut scope_values = merged_source_bindings(assignments, &scope);

    for (index, ident) in identifiers.into_iter().enumerate() {
        let variable_name = node_text(ident, code).to_string();
        let assignment = evaluate_assignment(
            variable_name.clone(),
            values.get(index).copied(),
            code,
            &scope_values,
        );
        let value = source_form(&assignment.value, assignment.literal);
        assignments.insert(
            AssignmentKey {
                scope: scope.clone(),
                variable_name: variable_name.clone(),
            },
            assignment,
        );
        scope_values.insert(variable_name.clone(), value);
        if let Some(value_node) = values.get(index)
            && node_text(*value_node, code)
                .trim_start()
                .starts_with("map[")
        {
            collect_map_literal_entries(
                variable_name,
                *value_node,
                code,
                scope.clone(),
                &scope_values,
                assignments,
            );
        }
    }
}

/// Evaluates one binding; `scope` holds source-form values.
fn evaluate_assignment(
    variable_name: String,
    value: Option<Node>,
    code: &str,
    scope: &HashMap<String, String>,
) -> Assignment {
    Assignment {
        variable_name,
        variable_type: String::new(),
        value: value
            .map(|value| evaluate_expression_node(value, code, scope))
            .unwrap_or_default(),
        literal: value.is_some_and(|value| is_literal_node(value, code, scope)),
    }
}

fn collect_local_assignments(
    body: Node,
    code: &str,
    function_signature: &str,
    assignments: &mut HashMap<AssignmentKey, Assignment>,
) {
    let scope = Scope::Function(function_signature.to_string());
    let mut scope_values = merged_source_bindings(assignments, &scope);
    walk_named(body, &mut |node| match node.kind() {
        "short_var_declaration" | "assignment_statement" => {
            let pairs = assignment_pairs(node, code);
            for (name, value_node) in pairs {
                let assignment =
                    evaluate_assignment(name.clone(), Some(value_node), code, &scope_values);
                // Preserve the previous binding when the assignment references
                // itself, e.g. `r.Body = wrap(r.Body)`.
                if references_binding(value_node, code, &name) {
                    continue;
                }
                assignments.insert(
                    AssignmentKey {
                        scope: scope.clone(),
                        variable_name: name.clone(),
                    },
                    assignment.clone(),
                );
                scope_values.insert(
                    name.clone(),
                    source_form(&assignment.value, assignment.literal),
                );
                collect_composite_field_assignments(
                    &name,
                    value_node,
                    code,
                    &scope,
                    &scope_values,
                    assignments,
                );
                if let Some(root) = selector_root(&name)
                    && source_bindings(assignments, &Scope::Global).contains_key(root)
                {
                    assignments.insert(
                        AssignmentKey {
                            scope: Scope::Global,
                            variable_name: name.clone(),
                        },
                        assignment,
                    );
                }
            }
        }
        "const_declaration" | "var_declaration" => {
            collect_declaration_assignments(node, code, scope.clone(), assignments);
            scope_values.extend(source_bindings(assignments, &scope));
        }
        "range_clause" => {
            let Some(iterable) = node.child_by_field_name("right") else {
                return;
            };
            let Some(binding) = node.child_by_field_name("left") else {
                return;
            };
            let Some(variable) = binding
                .named_children(&mut binding.walk())
                .filter(|child| child.kind() == "identifier")
                .last()
            else {
                return;
            };
            let name = node_text(variable, code).to_string();
            let value = evaluate_expression_node(iterable, code, &scope_values);
            assignments.insert(
                AssignmentKey {
                    scope: scope.clone(),
                    variable_name: name.clone(),
                },
                Assignment {
                    variable_name: name.clone(),
                    variable_type: "".to_string(),
                    value: value.clone(),
                    literal: false,
                },
            );
            scope_values.insert(name, value);
        }
        _ => {}
    });
}

/// Records literal fields of local Go configuration records for later selector resolution.
fn collect_composite_field_assignments(
    base: &str,
    node: Node,
    code: &str,
    scope: &Scope,
    scope_values: &HashMap<String, String>,
    assignments: &mut HashMap<AssignmentKey, Assignment>,
) {
    collect_composite_field_assignments_at_depth(
        base,
        node,
        code,
        scope,
        scope_values,
        assignments,
        0,
    );
}

/// Traverses struct-literal wrappers without following arbitrarily deep syntax trees.
fn collect_composite_field_assignments_at_depth(
    base: &str,
    node: Node,
    code: &str,
    scope: &Scope,
    scope_values: &HashMap<String, String>,
    assignments: &mut HashMap<AssignmentKey, Assignment>,
    depth: usize,
) {
    if depth >= 8 {
        return;
    }
    if node.kind() != "composite_literal" {
        if matches!(
            node.kind(),
            "literal_element" | "literal_value" | "keyed_element"
        ) {
            for child in node.named_children(&mut node.walk()) {
                collect_composite_field_assignments_at_depth(
                    base,
                    child,
                    code,
                    scope,
                    scope_values,
                    assignments,
                    depth + 1,
                );
            }
        }
        return;
    }
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    for element in body.named_children(&mut body.walk()) {
        if element.kind() != "keyed_element" {
            continue;
        }
        let mut children = operands(element).into_iter();
        let (Some(key), Some(value)) = (children.next(), children.next()) else {
            continue;
        };
        let name = format!("{base}.{}", node_text(key, code));
        assignments.insert(
            AssignmentKey {
                scope: scope.clone(),
                variable_name: name.clone(),
            },
            evaluate_assignment(name.clone(), Some(value), code, scope_values),
        );
        collect_composite_field_assignments_at_depth(
            &name,
            value,
            code,
            scope,
            scope_values,
            assignments,
            depth + 1,
        );
    }
}

fn assignment_pairs<'a>(node: Node<'a>, code: &'a str) -> Vec<(String, Node<'a>)> {
    let mut left_values = Vec::new();
    let mut right_values = Vec::new();
    let mut seen_right = false;

    for child in operands(node) {
        match child.kind() {
            "expression_list" => {
                let values = operands(child);
                if !seen_right {
                    left_values.extend(values);
                    seen_right = true;
                } else {
                    right_values.extend(values);
                }
            }
            _ => {
                if !seen_right && matches!(child.kind(), "identifier" | "selector_expression") {
                    left_values.push(child);
                } else {
                    seen_right = true;
                    right_values.push(child);
                }
            }
        }
    }

    left_values
        .into_iter()
        .zip(right_values)
        .filter_map(|(left, right)| {
            if !matches!(left.kind(), "identifier" | "selector_expression") {
                return None;
            }
            Some((node_text(left, code).to_string(), right))
        })
        .collect()
}

/// Names of `var a, b = 1, 2` with their values.
fn declared_pairs<'a>(spec: Node<'a>, code: &str) -> Vec<(String, Node<'a>)> {
    let values = spec.child_by_field_name("value").map(operands);
    spec.children_by_field_name("name", &mut spec.walk())
        // The field also holds the commas.
        .filter(Node::is_named)
        .map(|name| node_text(name, code).to_string())
        .zip(values.unwrap_or_default())
        .collect()
}

fn collect_map_literal_entries(
    variable_name: String,
    value_node: Node,
    code: &str,
    scope: Scope,
    scope_values: &HashMap<String, String>,
    assignments: &mut HashMap<AssignmentKey, Assignment>,
) {
    let mut value_cursor = value_node.walk();
    for child in value_node.named_children(&mut value_cursor) {
        let mut entry_cursor = child.walk();
        for entry in child.named_children(&mut entry_cursor) {
            if entry.kind() != "keyed_element" {
                continue;
            }

            let mut children = operands(entry).into_iter();
            let Some(key_node) = children.next() else {
                continue;
            };
            let Some(value_node) = children.next() else {
                continue;
            };
            let key = evaluate_expression_node(key_node, code, scope_values);
            let entry_name = format!("{variable_name}[{key}]");

            assignments.insert(
                AssignmentKey {
                    scope: scope.clone(),
                    variable_name: entry_name.clone(),
                },
                evaluate_assignment(entry_name, Some(value_node), code, scope_values),
            );
        }
    }
}

fn selector_root(selector: &str) -> Option<&str> {
    selector.split_once('.').map(|(root, _)| root)
}

fn collect_call_statements(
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
                    let resolved = source_form(
                        &evaluate_expression_node(value, code, scope),
                        is_literal_node(value, code, scope),
                    );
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

/// Checks whether an expression refers to the assignment target as a complete Go token.
/// A substring check incorrectly treats `c := grpc.Dial(...)` as self-referential because
/// the one-letter variable occurs within `grpc`.
/// Whether `value` mentions `name` as an identifier or selector, as in
/// `r.Body = wrap(r.Body)`. Text inside string literals never counts, so
/// `api := router.Group("/api")` is not self-referential.
pub(super) fn references_binding(value: Node, code: &str, name: &str) -> bool {
    if matches!(value.kind(), "identifier" | "selector_expression")
        && node_text(value, code) == name
    {
        return true;
    }
    value
        .named_children(&mut value.walk())
        .any(|child| references_binding(child, code, name))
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
