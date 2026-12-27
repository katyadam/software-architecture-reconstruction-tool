//! Calls of `URI`, `URL` and `UriComponentsBuilder` as the text of the URL that they give.

use models::ir::ast::Expr;
use tree_sitter::Node;

use super::matcher::simple_name;
use crate::util::{named_operands, node_field_text};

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
        return Some(args.clone());
    }
    let mut parts = built(object)?;
    match name {
        "path" => push_path(&mut parts, args.first()?)?,
        "build" | "encode" | "expand" | "buildAndExpand" => {}
        query if query.starts_with("query") => {}
        _ => return None,
    }
    Some(parts)
}

/// Adds `path` with one slash between it and a host or a slash before it. `None` if it has no slash
/// and what is before it is not known.
fn push_path(parts: &mut Vec<Expr>, path: &Expr) -> Option<()> {
    if let Expr::Literal(text) = path {
        let is_host = |url: &str| url.split_once("://").is_some_and(|(_, h)| !h.contains('/'));
        match parts.last_mut() {
            Some(Expr::Literal(url)) if text.starts_with('/') => {
                url.truncate(url.trim_end_matches('/').len());
            }
            Some(Expr::Literal(url)) if is_host(url) => url.push('/'),
            Some(Expr::Literal(_)) => {}
            _ if text.starts_with('/') => {}
            _ => return None,
        }
    }
    parts.push(path.clone());
    Some(())
}
