use models::{
    Parameter,
    ir::ast::{CallableAst, Expr, SiteKind, Stmt},
};
use tree_sitter::Node;

use crate::{
    blocks::{MAX_LEAVES, may_run, may_stop_after_each},
    call_site::either,
    error::ParseError,
    java::{
        blocks::{has_break, parse_nested, unknown},
        builders,
        string_calls::as_concat,
    },
    util::{named_operands, node_field_text, node_text, site},
};

/// Methods and constructors, nested ones included.
pub fn find_method_nodes(root: Node) -> Vec<Node> {
    let mut methods = Vec::new();
    let mut cursor = root.walk();
    for child in root.named_children(&mut cursor) {
        if matches!(
            child.kind(),
            "method_declaration" | "constructor_declaration"
        ) {
            methods.push(child);
        }
        methods.extend(find_method_nodes(child));
    }
    methods
}

/// The code of a method, a constructor or an initialiser.
pub fn parse_method(node: Node, code: &str) -> Result<CallableAst, ParseError> {
    let body = if let Some(body_node) = node.child_by_field_name("body") {
        let statements = parse_block(body_node, code)?;
        match statements.is_empty() {
            // Not abstract.
            true => vec![Stmt::Empty],
            false => statements,
        }
    } else if node.kind() != "method_declaration" {
        // An initialiser: a block or a declaration.
        parse_block(node, code)?
    } else {
        Vec::new()
    };
    Ok(CallableAst {
        statements: body,
        nested: vec![],
        start: node.start_byte() as u32,
    })
}

/// Extract `models::callables::Parameter` list from a Java `formal_parameters` node.
pub(crate) fn parse_callable_parameters(node: Node, source: &str) -> Vec<Parameter> {
    node.named_children(&mut node.walk())
        .filter(|n| n.kind() == "formal_parameter")
        .filter_map(|param| {
            let name = node_field_text(param, "name", source).ok()?;
            let datatype = node_field_text(param, "type", source).ok()?;
            Some(Parameter {
                name,
                datatype: Some(datatype),
                initial_value: None,
            })
        })
        .collect()
}

/// Parses the text of a single Java expression.
pub fn parse_expression(text: &str) -> Option<Expr> {
    with_expression(text, |node, code| parse_expr(node, code).ok())
}

/// The expression in the parentheses and casts of `text`, if it has any.
pub fn without_wrappers(text: &str) -> Option<String> {
    // Spares the others the parser.
    if !text.starts_with('(') {
        return None;
    }
    with_expression(text, |node, code| {
        let inner = std::iter::successors(wrapped_operand(node), |n| wrapped_operand(*n));
        node_text(inner.last()?, code).ok()
    })
}

fn with_expression<T>(text: &str, read: impl FnOnce(Node, &str) -> Option<T>) -> Option<T> {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&super::ts_language()).ok()?;
    let code = format!("class C {{ Object o = {text}; }}");
    let tree = parser.parse(&code, None)?;
    if tree.root_node().has_error() {
        return None;
    }
    let class = tree.root_node().named_child(0)?;
    let field = class.child_by_field_name("body")?.named_child(0)?;
    let declarator = field.child_by_field_name("declarator")?;
    read(declarator.child_by_field_name("value")?, &code)
}

/// Statements of a block, or of another node with statements in it. What stands after a
/// `break` or `continue` may not run.
pub(super) fn parse_block(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = Vec::new();
    let mut groups = Vec::new();
    for part in node.named_children(&mut node.walk()) {
        stmts.extend(match node.kind() {
            "block" => parse_stmt(part, source)?,
            _ => parse_stmt_or_block(part, source)?,
        });
        if groups.len() < MAX_LEAVES && has_break(part) {
            groups.push(std::mem::take(&mut stmts));
        }
    }
    groups.push(stmts);
    Ok(may_stop_after_each(groups))
}

/// The statement behind its position marker, after those of the lambdas and `switch` expressions in its parts. Small, as
/// each level of nested blocks needs its stack frame.
pub(super) fn parse_stmt(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = vec![site(node, SiteKind::Statement)];
    stmts.extend(builders::change(node, source));
    stmts.extend(match node.kind() {
        "return_statement" | "assignment_expression" | "local_variable_declaration" => {
            parse_value_stmt(node, source)?
        }
        "if_statement" => parse_if(node, source)?,
        "try_statement" | "try_with_resources_statement" => parse_try(node, source)?,
        _ => parse_nested(node, source),
    });
    let is_exit = || node_text(node, source).is_ok_and(|text| text.starts_with("System.exit("));
    if node.kind() == "throw_statement" || node.kind() == "expression_statement" && is_exit() {
        stmts.push(Stmt::Raise);
    }
    Ok(stmts)
}

/// A statement that gives a value: `return`, an assignment or a declaration.
fn parse_value_stmt(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = Vec::new();
    match node.kind() {
        "return_statement" => {
            let expr = parse_value(first_operand(node), source, &mut stmts)?;
            stmts.push(Stmt::Return(expr));
        }

        "assignment_expression" => {
            let name = node_field_text(node, "left", source)?;
            let right = node.child_by_field_name("right");
            let mut value = parse_value(right, source, &mut stmts)?;
            match node_field_text(node, "operator", source)?.as_str() {
                "=" => {}
                "+=" => value = Expr::Concat(Box::new(Expr::Var(name.clone())), Box::new(value)),
                _ => value = Expr::Empty,
            }
            stmts.push(Stmt::Assignment { name, value });
        }
        "local_variable_declaration" => {
            let datatype = node_field_text(node, "type", source)?;
            for declarator in node.children_by_field_name("declarator", &mut node.walk()) {
                let name = node_field_text(declarator, "name", source)?;
                let value = declarator.child_by_field_name("value");
                let value = parse_value(value, source, &mut stmts)?;
                stmts.push(Stmt::Declaration {
                    name,
                    dtype: Some(datatype.clone()),
                    value,
                });
            }
        }

        _ => {}
    }
    Ok(stmts)
}

/// The value of `node`; the statements inside it go to `stmts`.
fn parse_value(
    node: Option<Node>,
    source: &str,
    stmts: &mut Vec<Stmt>,
) -> Result<Expr, ParseError> {
    let Some(node) = node else {
        return Ok(Expr::Empty);
    };
    stmts.extend(may_run(parse_nested(node, source)));
    parse_expr(node, source)
}

fn parse_if(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = Vec::new();
    let condition_node = node
        .child_by_field_name("condition")
        .ok_or(ParseError::FieldNotFound(
            "if statement should have condition".to_string(),
        ))?;
    stmts.extend(may_run(parse_nested(condition_node, source)));
    let condition = parse_expr(condition_node, source)?;

    let then_branch_node =
        node.child_by_field_name("consequence")
            .ok_or(ParseError::FieldNotFound(
                "if statement should have then block".to_string(),
            ))?;
    let then_branch = parse_stmt_or_block(then_branch_node, source)?;

    let else_branch: Option<Vec<Stmt>> = if let Some(n) = node.child_by_field_name("alternative") {
        let else_statements = parse_stmt_or_block(n, source)?;
        Some(else_statements)
    } else {
        None
    };

    stmts.push(Stmt::If {
        condition,
        then_branch,
        else_branch,
    });
    Ok(stmts)
}

fn parse_try(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut try_branch = Vec::new();
    let mut catches = Vec::new();
    let mut last = Vec::new();
    for child in node.named_children(&mut node.walk()) {
        match child.kind() {
            "resource_specification" => {
                for resource in child.named_children(&mut child.walk()) {
                    try_branch.extend(parse_nested(resource, source));
                    try_branch.extend(unknown(resource, source));
                }
            }
            "block" => try_branch.extend(parse_block(child, source)?),
            "catch_clause" => {
                if let Some(body) = child.child_by_field_name("body") {
                    catches.push(parse_block(body, source)?);
                }
            }
            "finally_clause" => {
                last = vec![site(child, SiteKind::Finally)];
                last.extend(parse_nested(child, source));
                last = may_run(last);
            }
            _ => {}
        }
    }
    let catch_branch = match catches.is_empty() {
        // Without a handler the error goes on.
        true => vec![Stmt::Raise],
        false => either(catches),
    };
    let mut stmts = vec![Stmt::TryCatch {
        try_branch,
        catch_branch,
    }];
    stmts.extend(last);
    Ok(stmts)
}

pub(super) fn parse_stmt_or_block(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    if node.kind() == "block" {
        parse_block(node, source)
    } else {
        parse_stmt(node, source)
    }
}

/// First named child that is not a comment.
fn first_operand(node: Node) -> Option<Node> {
    node.named_children(&mut node.walk())
        .find(|child| !child.is_extra())
}

/// What is in the parentheses or the cast `node` and has its value. A cast to a primitive type
/// can change it: `(char) 47`.
fn inner_operand(node: Node) -> Option<Node> {
    let datatype = node.child_by_field_name("type").map(|t| t.kind());
    match node.kind() {
        "parenthesized_expression" => first_operand(node),
        "cast_expression" if !matches!(datatype, Some("integral_type" | "floating_point_type")) => {
            node.child_by_field_name("value")
        }
        _ => None,
    }
}

/// [`inner_operand`], but not of a choice: without its parentheses it would not read as one operand.
pub fn wrapped_operand(node: Node) -> Option<Node> {
    inner_operand(node).filter(|n| !matches!(n.kind(), "ternary_expression" | "switch_expression"))
}

/// A receiver or an argument: `this` and `this.host` keep their name.
fn parse_operand(node: Node, source: &str) -> Result<Expr, ParseError> {
    if let Some(inner) = wrapped_operand(node) {
        return parse_operand(inner, source);
    }
    match node.kind() {
        "field_access" | "this" => Ok(Expr::Var(node_text(node, source)?)),
        _ => parse_expr(node, source),
    }
}

/// `Urls.BASE`. Unlike a name, an attribute without a value does not fail the evaluation.
fn parse_field_access(node: Node, source: &str) -> Result<Expr, ParseError> {
    Ok(Expr::Attr {
        object: Box::new(Expr::Var(node_field_text(node, "object", source)?)),
        field: node_field_text(node, "field", source)?,
    })
}

pub fn parse_expr(node: Node, source: &str) -> Result<Expr, ParseError> {
    if let Some(inner) = inner_operand(node) {
        return parse_expr(inner, source);
    }
    match node.kind() {
        "true" => Ok(Expr::Literal("true".to_string())),
        "false" => Ok(Expr::Literal("false".to_string())),
        // Escaped like in a string.
        "character_literal" if node_text(node, source)? == "'\"'" => {
            Ok(Expr::Literal("\\\"".to_string()))
        }
        "string_literal" | "character_literal" => Ok(Expr::Literal(crate::strings::strip_quotes(
            &node_text(node, source)?,
        ))),

        "decimal_integer_literal" => Ok(Expr::Literal(crate::strings::strip_quotes(&node_text(
            node, source,
        )?))),

        "identifier" => Ok(Expr::Var(node_text(node, source)?)),

        "field_access" => parse_field_access(node, source),

        "binary_expression" => {
            let op = node_field_text(node, "operator", source)?;

            if op == "+" {
                let left_node = node
                    .child_by_field_name("left")
                    .ok_or(ParseError::FieldNotFound("left operand".to_string()))?;
                let right_node = node
                    .child_by_field_name("right")
                    .ok_or(ParseError::FieldNotFound("right operand".to_string()))?;
                let left = parse_expr(left_node, source)?;
                let right = parse_expr(right_node, source)?;
                Ok(Expr::Concat(Box::new(left), Box::new(right)))
            } else {
                Ok(Expr::Empty)
            }
        }

        "method_invocation" => parse_call(node, source),
        "object_creation_expression" => Ok(builders::text_of(node, source).unwrap_or_default()),
        "ternary_expression" => parse_choice(node, source),

        _ => Ok(Expr::Empty),
    }
}

/// `a ? b : c`: each of both is possible.
fn parse_choice(node: Node, source: &str) -> Result<Expr, ParseError> {
    let sides = named_operands(node).into_iter().skip(1);
    let sides = sides.filter(|side| side.kind() != "null_literal");
    let mut vals = vec![];
    for side in sides {
        match parse_expr(side, source)? {
            Expr::Joined { vals: nested } => vals.extend(nested),
            value => vals.push(value),
        }
    }
    Ok(Expr::Joined { vals })
}

fn parse_call(node: Node, source: &str) -> Result<Expr, ParseError> {
    if let Some(text) = builders::text_of(node, source) {
        return Ok(text);
    }
    let name = node_field_text(node, "name", source)?;
    let receiver = node
        .child_by_field_name("object")
        .and_then(|n| parse_operand(n, source).ok())
        .map(Box::new);
    let args_node = node
        .child_by_field_name("arguments")
        .ok_or(ParseError::FieldNotFound("method arguments".to_string()))?;
    let args = named_operands(args_node).into_iter();
    let args = args.map(|arg| parse_operand(arg, source));
    let args: Vec<Expr> = args.collect::<Result<_, _>>()?;
    let text = as_concat(&name, receiver.as_deref(), &args);
    Ok(text.unwrap_or(Expr::Call {
        name,
        receiver,
        args,
    }))
}
