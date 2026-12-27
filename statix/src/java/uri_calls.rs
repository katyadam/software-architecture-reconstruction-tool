//! Calls of `URI`, `URL` and `UriComponentsBuilder` as the text of the URL that they give.

use models::ir::ast::Expr;
use tree_sitter::Node;

use super::matcher::simple_name;
use crate::{
    expr::CONCAT_CALL,
    util::{named_operands, node_field_text},
};

/// `x` of `URI.create(x)`, `new URI(x)` and `new URL(x)`, also with `.toString()` or the like.
pub(super) fn address<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    let field = |name| node_field_text(node, name, source).unwrap_or_default();
    let class = match (node.kind(), field("name").as_str()) {
        ("method_invocation", "toString" | "toURI" | "toURL") => {
            return address(node.child_by_field_name("object")?, source);
        }
        ("method_invocation", "create") => field("object"),
        ("object_creation_expression", _) => field("type"),
        _ => return None,
    };
    let class = simple_name(&class);
    // A project class can have the name too.
    let is_imported = |package| source.contains(&format!("{package}{class};"));
    let is_address = matches!(class, "URI" | "URL")
        && source.contains("java.net.")
        && (is_imported("java.net.") || !is_imported("."));
    let arguments = named_operands(node.child_by_field_name("arguments")?);
    arguments
        .first()
        .filter(|_| is_address && arguments.len() == 1)
        .copied()
}

/// The parts of the URL that `builder` has: `UriComponentsBuilder.fromHttpUrl(url).path("/a")`. The
/// query does not decide on the endpoint. `None` after any other call: it can change the URL.
pub(super) fn built(builder: &Expr) -> Option<Vec<Expr>> {
    let (name, object, args) = match builder {
        Expr::Call {
            name,
            receiver,
            args,
        } => (name.as_str(), receiver.as_deref()?, args),
        _ => return None,
    };
    let is_new = matches!(object, Expr::Var(class) if simple_name(class) == "UriComponentsBuilder");
    if is_new && matches!(name, "fromHttpUrl" | "fromUriString") {
        return Some(vec![args.first()?.clone()]);
    }
    let mut parts = built(object)?;
    match name {
        // Without a slash, the text before it decides whether one is added.
        "path" if first_text(args.first()?).is_none_or(|text| text.starts_with('/')) => {
            parts.extend(args.clone());
        }
        "build" | "encode" | "expand" | "buildAndExpand" => {}
        query if query.starts_with("query") => {}
        _ => return None,
    }
    Some(parts)
}

/// The literal that `path` starts with.
fn first_text(path: &Expr) -> Option<&str> {
    match path {
        Expr::Literal(text) => Some(text),
        Expr::Concat(left, _) => first_text(left),
        Expr::Call { name, args, .. } if name == CONCAT_CALL => first_text(args.first()?),
        _ => None,
    }
}
