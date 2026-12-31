use models::{
    Parameter,
    ir::ast::{CallableAst, Expr, Stmt},
};
use tree_sitter::Node;

use crate::{
    error::ParseError,
    java::{
        builders, client_bases, statements::parse_block, string_calls::as_concat,
        switch_values::switch_values, uri_calls::address,
    },
    util::{named_operands, node_field_text, node_text},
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
        let inner =
            std::iter::successors(wrapped_operand(node, code), |n| wrapped_operand(*n, code));
        node_text(inner.last()?, code).ok()
    })
}

pub fn with_expression<T>(text: &str, read: impl FnOnce(Node, &str) -> Option<T>) -> Option<T> {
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

/// First named child that is not a comment.
pub(super) fn first_operand(node: Node) -> Option<Node> {
    node.named_children(&mut node.walk())
        .find(|child| !child.is_extra())
}

/// What is in `node` and has its value: in parentheses, a cast, an assignment or `URI.create(..)`. A
/// cast to a primitive type can change it: `(char) 47`.
fn inner_operand<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    let datatype = node.child_by_field_name("type").map(|t| t.kind());
    match node.kind() {
        "parenthesized_expression" => first_operand(node),
        "cast_expression" if !matches!(datatype, Some("integral_type" | "floating_point_type")) => {
            node.child_by_field_name("value")
        }
        "assignment_expression" if node.child_by_field_name("operator")?.kind() == "=" => {
            node.child_by_field_name("right")
        }
        _ => address(node, source),
    }
}

/// [`inner_operand`], but not of a choice: without its parentheses it would not read as one operand.
pub fn wrapped_operand<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    inner_operand(node, source)
        .filter(|n| !matches!(n.kind(), "ternary_expression" | "switch_expression"))
}

/// A receiver or an argument: `this` and `this.host` keep their name.
fn parse_operand(node: Node, source: &str) -> Result<Expr, ParseError> {
    if let Some(inner) = wrapped_operand(node, source) {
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
    if let Some(inner) = inner_operand(node, source) {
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
        "ternary_expression" | "switch_expression" => Ok(parse_choice(node, source)),

        _ => Ok(Expr::Empty),
    }
}

/// `a ? b : c` or a `switch` with values: each of them is possible.
fn parse_choice(node: Node, source: &str) -> Expr {
    let mut sides = match node.kind() {
        "switch_expression" => switch_values(node),
        _ => named_operands(node).into_iter().skip(1).collect(),
    };
    sides.retain(|side| side.kind() != "null_literal");
    let vals =
        sides.into_iter().flat_map(
            |side| match parse_operand(side, source).unwrap_or_default() {
                Expr::Joined { vals } => vals,
                value => vec![value],
            },
        );
    let vals = vals.collect();
    Expr::Joined { vals }
}

fn parse_call(node: Node, source: &str) -> Result<Expr, ParseError> {
    if let Some(text) = builders::text_of(node, source) {
        return Ok(text);
    }
    if let Some(base) = client_bases::client_base(node, source) {
        return parse_operand(base, source);
    }
    let name = node_field_text(node, "name", source)?;
    let object = node.child_by_field_name("object");
    // A part of an address, `URI.create(..).getPath()`, or a request of a client.
    let is_part =
        |n| address(n, source).is_some() || client_bases::client_base(n, source).is_some();
    if object.is_some_and(is_part) || client_bases::is_made(node, source) {
        return Ok(Expr::Empty);
    }
    let receiver = object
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
