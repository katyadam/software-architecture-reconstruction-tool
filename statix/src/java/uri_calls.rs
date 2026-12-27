//! Calls of `URI`, `URL` and `UriComponentsBuilder` as the text of the URL that they give.

use models::ir::ast::Expr;
use tree_sitter::Node;

use super::matcher::simple_name;
use crate::util::{named_operands, node_field_text};

/// `x` of `URI.create(x)`, `new URI(x)` and `new URL(x)`, also with `.toString()` or the like.
pub(super) fn address<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    let field = |name| node_field_text(node, name, source).unwrap_or_default();
    let is_address = match (node.kind(), field("name").as_str()) {
        ("method_invocation", "toString" | "toURI" | "toURL") => {
            return address(node.child_by_field_name("object")?, source);
        }
        ("method_invocation", "create") => simple_name(&field("object")) == "URI",
        ("object_creation_expression", _) => matches!(simple_name(&field("type")), "URI" | "URL"),
        _ => false,
    };
    let arguments = node.child_by_field_name("arguments");
    let arguments = named_operands(arguments.filter(|_| is_address)?);
    arguments.first().filter(|_| arguments.len() == 1).copied()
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
    if is_new && matches!(name, "fromHttpUrl" | "fromUriString" | "fromUri") {
        return Some(args.clone());
    }
    let mut parts = built(object)?;
    match name {
        "path" => parts.extend(args.clone()),
        "pathSegment" => {
            let slash = Expr::Literal("/".to_string());
            parts.extend(args.iter().flat_map(|part| [slash.clone(), part.clone()]));
        }
        "build" | "encode" | "expand" | "buildAndExpand" => {}
        query if query.starts_with("query") => {}
        _ => return None,
    }
    Some(parts)
}
