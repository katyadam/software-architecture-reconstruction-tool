use std::collections::HashSet;

use models::{
    Parameter,
    ir::ast::{CallableAst, Expr, NestedRef, SiteKind, Stmt},
};
use tree_sitter::Node;

use super::blocks::{
    in_function, is_exit, keeps_old_value, parse_contained, parse_finally, parse_loop, parse_match,
    suppresses,
};
use crate::{
    blocks::{MAX_LEAVES, has_break, may_run, may_stop_after_each},
    call_site::{either, never_passed},
    error::ParseError,
    or_value::OR_CALL,
    python::{env_lookup::env_lookup, matcher::python_convert_full_header_to_mangled_name},
    strings,
    symbolic::{has_effect, is_own_field},
    util::{named_operands, node_field_text, node_text, node_text_without_comments, site},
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

pub(super) fn parse_block(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = Vec::new();
    let mut groups = Vec::new();
    let mut cursor = node.walk();

    for child in node.named_children(&mut cursor) {
        if !is_read(child) {
            stmts.extend(unread(child, source));
        }
        stmts.push(site(child, SiteKind::Statement));
        for scope in inner_scopes(child) {
            let kind = match scope.kind() {
                "lambda" => SiteKind::Later,
                _ => SiteKind::Statement,
            };
            let mut inside = vec![site(scope, kind)];
            inside.extend(unread(scope, source));
            inside.push(site(scope, SiteKind::Statement));
            // What it binds is gone after it.
            stmts.push(Stmt::If {
                condition: Expr::Literal("false".to_string()),
                then_branch: inside,
                else_branch: None,
            });
        }
        match child.kind() {
            // Difference between Python and Java is the declaration style. For Python we are using Declare-on-Write
            "expression_statement" => {
                let inner = child.named_child(0).ok_or(ParseError::FieldNotFound(
                    "expression_statement inner".to_string(),
                ))?;
                if inner.kind() == "assignment" {
                    stmts.extend(parse_assignment(inner, source, scope_vars)?);
                } else if is_exit(inner, source) {
                    stmts.push(Stmt::Raise);
                }
            }
            "if_statement" => {
                stmts.push(parse_if(child, source, scope_vars)?);
            }
            "try_statement" => {
                stmts.extend(parse_try(child, source, scope_vars)?);
            }
            "with_statement" => stmts.extend(parse_with(child, source, scope_vars)?),
            "return_statement" => {
                // Unlike an unknown value, `None` is never a URL.
                let none = || Ok(Expr::Literal("None".to_string()));
                let expr = named_operands(child)
                    .first()
                    .map_or_else(none, |n| parse_expr(*n, source))?;
                stmts.push(Stmt::Return(expr));
            }
            "raise_statement" => stmts.push(Stmt::Raise),
            "break_statement" | "continue_statement" => stmts.push(Stmt::Leave),
            "for_statement" | "while_statement" if in_function(child) => {
                stmts.extend(parse_loop(child, source, scope_vars));
            }
            "match_statement" if in_function(child) => {
                stmts.extend(parse_match(child, source, scope_vars))
            }
            _ => {}
        }
        if groups.len() < MAX_LEAVES && has_break(child, &OWN_BREAKS) {
            groups.push(std::mem::take(&mut stmts));
        }
    }
    groups.push(stmts);
    Ok(may_stop_after_each(groups))
}

/// `with` / `async with`: no block scope in Python, so the body joins the current scope.
fn parse_with(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Vec<Stmt>, ParseError> {
    let body = node
        .child_by_field_name("body")
        .ok_or(ParseError::FieldNotFound("with body".to_string()))?;
    let mut stmts = Vec::new();
    for name in with_aliases(node, source)? {
        stmts.push(bind_unknown(name, scope_vars));
    }
    let body = parse_block(body, source, scope_vars)?;
    match suppresses(node, source) {
        true => stmts.push(Stmt::TryCatch {
            try_branch: body,
            catch_branch: vec![],
        }),
        false => stmts.extend(body),
    }
    Ok(stmts)
}

fn parse_assignment(
    inner: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = Vec::new();
    let name = node_field_text(inner, "left", source)?;

    // This is really weird Python thing:
    // a = 5
    // a: int
    // This means |a| gets 5 and in the next line gets datatype int, but still remains 5
    // Tree-sitter takes declaration as assignment without RHS
    if let Some(right_node) = inner.child_by_field_name("right") {
        let value = parse_expr(right_node, source)?;
        let targets = unpacked_names(inner, source);
        // `a = b = x` and `a, o.b = x`: only the whole left side has a value.
        if right_node.kind() == "assignment" {
            stmts.extend(unread(right_node, source));
        } else if targets.is_empty() && left_is_pattern(inner) {
            stmts.extend(unread(inner, source));
        }
        if keeps_old_value(inner, &value, source) {
            stmts.push(Stmt::Unread(name.clone()));
            stmts.push(Stmt::Replay {
                name: name.clone(),
                value,
            });
        } else {
            stmts.push(bind(name.clone(), value, scope_vars));
        }
        for (at, target) in targets.into_iter().enumerate() {
            let element = Expr::Attr {
                object: Box::new(Expr::Var(name.clone())),
                field: at.to_string(),
            };
            stmts.push(bind(target, element, scope_vars));
        }
    } else {
        stmts.push(Stmt::Declaration {
            name,
            dtype: None,
            value: Expr::Empty,
        });
    }
    Ok(stmts)
}

/// Statements whose `break`s leave only them.
pub(super) const OWN_BREAKS: [&str; 2] = ["for_statement", "while_statement"];

/// Is the value known that a statement gives to its names?
fn is_read(stmt: Node) -> bool {
    stmt.named_child(0)
        .is_none_or(|inner| inner.kind() != "augmented_assignment")
}

/// The names that code below `node` binds, without a value.
fn unread(node: Node, source: &str) -> Vec<Stmt> {
    let names = bound_names(node, false, source).into_iter();
    names.map(Stmt::Unread).collect()
}

/// The names that code below `node` binds, not that of nested functions and classes.
/// `is_target`: `node` itself is what gets a value.
pub(super) fn bound_names(node: Node, is_target: bool, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut pending = vec![(node, is_target)];
    while let Some((node, is_target)) = pending.pop() {
        match node.kind() {
            "identifier" if is_target => names.extend(node_text(node, source)),
            "function_definition" | "class_definition" => {}
            // `a.b = 1` and `a[0] = 1` bind no name.
            "attribute" | "subscript" => {}
            kind => {
                let target = match kind {
                    "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause" => {
                        node.child_by_field_name("left")
                    }
                    "lambda" => node.child_by_field_name("parameters"),
                    _ => None,
                };
                let children = named_operands(node).into_iter();
                pending.extend(children.map(|n| (n, is_target || Some(n) == target)));
            }
        }
    }
    names
}

/// The outermost lambdas and comprehensions in the expressions of a statement, not in the
/// blocks below it.
fn inner_scopes(stmt: Node) -> Vec<Node> {
    let mut found = Vec::new();
    let mut pending = vec![stmt];
    while let Some(node) = pending.pop() {
        match node.kind() {
            "lambda"
            | "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression" => found.push(node),
            "block" => {}
            _ => pending.extend(named_operands(node)),
        }
    }
    found
}

/// Names bound by `with a() as x, b() as y:`. Tuple targets are skipped.
fn with_aliases(with_stmt: Node, source: &str) -> Result<Vec<String>, ParseError> {
    let mut names = Vec::new();
    let mut cursor = with_stmt.walk();
    for clause in with_stmt.named_children(&mut cursor) {
        let mut items = clause.walk();
        for item in clause.named_children(&mut items) {
            let alias = item
                .child_by_field_name("value")
                .filter(|v| v.kind() == "as_pattern")
                .and_then(|v| v.child_by_field_name("alias"));
            if let Some(alias) = alias {
                let name = node_text(alias, source)?;
                if name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    names.push(name);
                }
            }
        }
    }
    Ok(names)
}

fn left_is_pattern(assignment: Node) -> bool {
    assignment
        .child_by_field_name("left")
        .is_some_and(|left| left.kind().contains("pattern"))
}

/// Names and own attributes that `a, self.b = ..` binds, by position. Empty unless every target is
/// one of those.
fn unpacked_names(assignment: Node, source: &str) -> Vec<String> {
    let left = assignment
        .child_by_field_name("left")
        .filter(|left| matches!(left.kind(), "pattern_list" | "tuple_pattern"));
    let Some(left) = left else {
        return vec![];
    };
    let names: Option<Vec<String>> = named_operands(left)
        .into_iter()
        .map(|n| {
            node_text(n, source).ok().filter(|name| {
                n.kind() == "identifier"
                    || n.kind() == "attribute"
                        && is_own_field(name)
                        && name.matches('.').count() == 1
            })
        })
        .collect();
    names.unwrap_or_default()
}

/// Binds `name` to an unknown value, so reading it later does not fail evaluation.
pub(super) fn bind_unknown(name: String, scope_vars: &mut HashSet<String>) -> Stmt {
    bind(name, Expr::Empty, scope_vars)
}

/// The first binding of a name declares it.
pub(super) fn bind(name: String, value: Expr, scope_vars: &mut HashSet<String>) -> Stmt {
    if scope_vars.insert(name.clone()) {
        Stmt::Declaration {
            name,
            dtype: None,
            value,
        }
    } else {
        Stmt::Assignment { name, value }
    }
}

fn parse_env_lookup(node: Node, source: &str) -> Option<Box<Expr>> {
    env_lookup(node, source).map(|lookup| Box::new(lookup.into_expr()))
}

/// `f"a" "b"`: Python joins adjacent literals. Comments between them are skipped.
fn parse_joined_strings(node: Node, source: &str) -> Result<Expr, ParseError> {
    node.named_children(&mut node.walk())
        .filter(|part| part.kind() == "string")
        .map(|part| {
            Ok(crate::strings::clean_python_string(
                &node_text_without_comments(part, source),
            ))
        })
        .collect::<Result<String, ParseError>>()
        .map(Expr::Literal)
}

/// A struct literal without a type whose fields are named by position.
fn parse_tuple(node: Node, source: &str) -> Result<Expr, ParseError> {
    let fields = named_operands(node)
        .into_iter()
        .enumerate()
        .map(|(at, element)| Ok((at.to_string(), parse_expr(element, source)?)))
        .collect::<Result<_, ParseError>>()?;
    Ok(Expr::StructLiteral {
        type_name: None,
        fields,
    })
}

/// `a or b or (c or d)`. Which value `and` has is not known, also as a side of `or`.
fn parse_or(node: Node, source: &str) -> Result<Expr, ParseError> {
    let is_or = |node: Node| {
        node.kind() == "boolean_operator"
            && node_field_text(node, "operator", source).is_ok_and(|operator| operator == "or")
    };
    if !is_or(node) {
        return Ok(Expr::Empty);
    }
    // The tree of a chain is as deep as the chain is long: a loop keeps the stack small.
    let mut args = Vec::new();
    let mut pending = vec![node];
    while let Some(node) = pending.pop() {
        if is_or(node) || node.kind() == "parenthesized_expression" {
            pending.extend(named_operands(node).into_iter().rev());
        } else if matches!(node.kind(), "boolean_operator" | "conditional_expression") {
            return Ok(Expr::Empty);
        } else {
            args.push(parse_expr(node, source)?);
        }
    }
    Ok(Expr::Call {
        name: OR_CALL.to_string(),
        receiver: None,
        args,
    })
}

/// Parses the text of a single Python expression.
pub fn parse_expression(text: &str) -> Option<Expr> {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&super::ts_language()).ok()?;
    // In parentheses it can have several lines.
    let code = format!("({text}\n)");
    let tree = parser.parse(&code, None)?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }
    parse_expr(root.named_child(0)?.named_child(0)?, &code).ok()
}

pub(super) fn parse_expr(node: Node, source: &str) -> Result<Expr, ParseError> {
    // Boxed: this function recurses per nesting level, so its frame must stay small.
    if let Some(lookup) = parse_env_lookup(node, source) {
        return Ok(*lookup);
    }
    match node.kind() {
        "tuple" | "expression_list" => parse_tuple(node, source),
        "string" => Ok(Expr::Literal(crate::strings::clean_python_string(
            &node_text_without_comments(node, source),
        ))),
        "concatenated_string" => parse_joined_strings(node, source),
        "parenthesized_expression" => named_operands(node)
            .first()
            .map_or(Ok(Expr::Empty), |inner| parse_expr(*inner, source)),
        "integer" => Ok(Expr::Literal(node_text(node, source)?)),
        "true" => Ok(Expr::Literal("True".to_string())),
        "false" => Ok(Expr::Literal("False".to_string())),
        "none" => Ok(Expr::Literal("None".to_string())),
        "boolean_operator" => parse_or(node, source),
        "identifier" => Ok(Expr::Var(node_text(node, source)?)),

        "await" => {
            let awaited = named_operands(node);
            let args = awaited.first().map(|inner| parse_expr(*inner, source));
            Ok(Expr::Call {
                name: AWAIT_CALL.to_string(),
                receiver: None,
                args: args.into_iter().collect::<Result<_, _>>()?,
            })
        }

        "attribute" => {
            let object_node = node
                .child_by_field_name("object")
                .ok_or(ParseError::FieldNotFound("attribute object".to_string()))?;
            let field = node_field_text(node, "attribute", source)?;
            let object = parse_expr(object_node, source)?;
            Ok(Expr::Attr {
                object: Box::new(object),
                field,
            })
        }

        "call" => {
            let function_node = node
                .child_by_field_name("function")
                .ok_or(ParseError::FieldNotFound("call function".to_string()))?;
            let args_node = node
                .child_by_field_name("arguments")
                .ok_or(ParseError::FieldNotFound("call arguments".to_string()))?;

            // Method call on an attribute: `receiver.method(args)`.
            // Encode as Call { name: method, args: [receiver, ...positional_args] }
            // so the evaluator can apply identity semantics for string methods (rstrip, etc.).
            if function_node.kind() == "attribute" {
                let receiver_node = function_node
                    .child_by_field_name("object")
                    .ok_or(ParseError::FieldNotFound("method receiver".to_string()))?;
                let method_name = node_field_text(function_node, "attribute", source)?;
                let receiver = parse_expr(receiver_node, source)?;
                let mut args = Vec::new();
                for arg in named_operands(args_node) {
                    args.push(parse_argument(arg, source)?);
                }
                return Ok(Expr::Call {
                    name: method_name,
                    receiver: Some(Box::new(receiver)),
                    args,
                });
            }

            let name = node_text(function_node, source)?;
            let mut args = Vec::new();
            for arg in named_operands(args_node) {
                args.push(parse_argument(arg, source)?);
            }
            Ok(Expr::Call {
                name,
                receiver: None,
                args,
            })
        }

        "binary_operator" => {
            let left_node = node
                .child_by_field_name("left")
                .ok_or(ParseError::FieldNotFound("left operand".to_string()))?;
            let right_node = node
                .child_by_field_name("right")
                .ok_or(ParseError::FieldNotFound("right operand".to_string()))?;
            let left = parse_expr(left_node, source)?;
            let right = parse_expr(right_node, source)?;
            let operator = node_field_text(node, "operator", source)?;

            if operator == "+" {
                Ok(Expr::Concat(Box::new(left), Box::new(right)))
            } else {
                Ok(Expr::Empty)
            }
        }
        _ => Ok(Expr::Empty),
    }
}

/// Type name of `name=value` in the arguments of a call, a struct literal with that one field.
/// `*args` and `**options` have no name.
pub const KEYWORD: &str = "$keyword";

/// Callee name of `await x`: unknown, unless the reader of the call knows what `x` runs.
pub const AWAIT_CALL: &str = "$await";

fn parse_argument(node: Node, source: &str) -> Result<Expr, ParseError> {
    let (name, value) = match node.kind() {
        "keyword_argument" => {
            let value = node
                .child_by_field_name("value")
                .ok_or(ParseError::FieldNotFound("argument value".to_string()))?;
            let value = parse_expr(value, source)?;
            (node_field_text(node, "name", source)?, value)
        }
        "list_splat" | "dictionary_splat" => (String::new(), Expr::Empty),
        _ => return parse_expr(node, source),
    };
    Ok(Expr::StructLiteral {
        type_name: Some(KEYWORD.to_string()),
        fields: vec![(name, value)],
    })
}

fn parse_if(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Stmt, ParseError> {
    // Every elif_clause and the else_clause are sibling `alternative` children.
    let alternatives: Vec<Node> = node
        .children_by_field_name("alternative", &mut node.walk())
        .collect();
    parse_conditional(node, &alternatives, source, scope_vars)
}

/// `node` has the condition and consequence (if_statement or elif_clause);
/// `rest` holds the alternatives after it, nested as the else branch.
fn parse_conditional(
    node: Node,
    rest: &[Node],
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Stmt, ParseError> {
    let condition_node = node
        .child_by_field_name("condition")
        .ok_or(ParseError::FieldNotFound("if condition".to_string()))?;
    let condition = match parse_expr(condition_node, source)? {
        // Which side is true does not tell which branch runs.
        Expr::Call { name, .. } if name == OR_CALL => Expr::Empty,
        condition => condition,
    };

    let consequence_node = node
        .child_by_field_name("consequence")
        .ok_or(ParseError::FieldNotFound("if consequence".to_string()))?;
    // Like `parse_try`: the evaluator runs each branch in its own scope, so a
    // variable first bound in the then branch is a Declaration in the else branch too.
    let mut else_scope = scope_vars.clone();
    let then_branch = parse_block(consequence_node, source, scope_vars)?;

    let else_branch = match rest.split_first() {
        None => None,
        Some((alt, later)) if alt.kind() == "elif_clause" => Some(vec![parse_conditional(
            *alt,
            later,
            source,
            &mut else_scope,
        )?]),
        // else_clause: actual statements are in its `body` field, not on the node itself
        Some((alt, _)) => {
            let body_node = alt
                .child_by_field_name("body")
                .ok_or(ParseError::FieldNotFound("else body".to_string()))?;
            Some(parse_block(body_node, source, &mut else_scope)?)
        }
    };
    scope_vars.extend(else_scope);

    Ok(Stmt::If {
        condition,
        then_branch,
        else_branch,
    })
}

fn parse_try(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Vec<Stmt>, ParseError> {
    let try_body_node = node
        .child_by_field_name("body")
        .ok_or(ParseError::FieldNotFound("try block".to_string()))?;

    // Snapshot scope before the try body so the except branch uses the same
    // baseline — variables declared in the try body are not in scope when an
    // exception is raised, so both branches should declare them independently.
    let scope_before = scope_vars.clone();
    let mut try_branch = parse_block(try_body_node, source, scope_vars)?;

    // Parse all except_clause children using the pre-try scope so variables
    // first assigned in the try body produce Declaration (not Assignment) in
    // the except branch, enabling the evaluator to join them correctly.
    let mut bound = HashSet::new();
    let (mut catches, mut other, mut last) = (Vec::new(), Vec::new(), Vec::new());
    for child in node.named_children(&mut node.walk()) {
        match child.kind() {
            "else_clause" => {
                try_branch.push(site(child, SiteKind::Else));
                if let Some(body) = child.child_by_field_name("body") {
                    other = parse_contained(body, source, scope_vars);
                }
            }
            "finally_clause" => last = parse_finally(child, source, scope_vars),
            // except_clause has no named "body" field in the tree-sitter Python grammar;
            // the suite is always the last named child (block or simple_statement).
            "except_clause" => {
                if let Some(body) = child.named_children(&mut child.walk()).last() {
                    let mut except_scope = scope_before.clone();
                    catches.push(parse_block(body, source, &mut except_scope)?);
                    bound.extend(except_scope);
                }
            }
            _ => {}
        }
    }

    scope_vars.extend(bound);
    let mut stmts = handled(try_branch, other, either(catches));
    stmts.extend(last);
    Ok(stmts)
}

/// `other`: the statements of the `else`.
fn handled(mut try_branch: Vec<Stmt>, other: Vec<Stmt>, catch_branch: Vec<Stmt>) -> Vec<Stmt> {
    // Handlers without an effect can be left out, so the way around the `else` must stay.
    try_branch.extend(
        match has_effect(&catch_branch) || never_passed(&catch_branch) {
            true => other,
            false => may_run(other),
        },
    );
    match catch_branch.is_empty() {
        true => try_branch,
        false => vec![Stmt::TryCatch {
            try_branch,
            catch_branch,
        }],
    }
}

/// Walk `node` (a function body block) and collect `NestedRef`s for every
/// `function_definition` or `decorated_definition` found as a direct or
/// indirect child, but NOT descending into those inner functions themselves.
/// `outer_vars` is the set of names declared in the enclosing function's scope;
/// it becomes the `captured` list on each `NestedRef`.
pub(crate) fn collect_nested_refs(
    node: Node,
    source: &str,
    outer_vars: &HashSet<String>,
) -> Vec<NestedRef> {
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
        captured: outer_vars.iter().cloned().collect(),
    })
}
