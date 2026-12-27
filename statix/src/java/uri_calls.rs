//! Calls of `URI`, `URL` and `UriComponentsBuilder` as the text of the URL that they give.

use models::ir::ast::Expr;
use tree_sitter::Node;

use super::matcher::simple_name;
use crate::util::{named_operands, node_field_text};

/// Methods of an address that give the whole of it.
const KEEPS_ADDRESS: &[&str] = &[
    "toString",
    "toASCIIString",
    "toExternalForm",
    "toURI",
    "toURL",
];

/// `x` of `URI.create(x)`, `new URI(x)` and `new URL(x)`, also with `.toString()` or the like.
pub(super) fn address<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    let field = |name| node_field_text(node, name, source).unwrap_or_default();
    let object = node.child_by_field_name("object");
    if KEEPS_ADDRESS.contains(&field("name").as_str()) {
        return address(object?, source);
    }
    let is_address = match node.kind() {
        "method_invocation" => field("name") == "create" && simple_name(&field("object")) == "URI",
        "object_creation_expression" => matches!(simple_name(&field("type")), "URI" | "URL"),
        _ => false,
    };
    let arguments = node.child_by_field_name("arguments");
    match named_operands(arguments.filter(|_| is_address)?)[..] {
        [text] => Some(text),
        _ => None,
    }
}

/// The parts of the URL that `builder` has: `UriComponentsBuilder.fromHttpUrl(url).path("/a")`. The
/// query does not decide on the endpoint. `None` after any other call: it can change the URL.
pub(super) fn built(builder: &Expr) -> Option<Vec<Expr>> {
    let Expr::Call {
        name,
        receiver: Some(object),
        args,
    } = builder
    else {
        return None;
    };
    if let (Expr::Var(class), [url]) = (object.as_ref(), &args[..])
        && matches!(name.as_str(), "fromHttpUrl" | "fromUriString" | "fromUri")
        && simple_name(class) == "UriComponentsBuilder"
    {
        return Some(vec![url.clone()]);
    }
    let mut parts = built(object)?;
    match name.as_str() {
        "path" => parts.extend(args.iter().cloned()),
        "pathSegment" => {
            let slash = || Expr::Literal("/".to_string());
            parts.extend(args.iter().flat_map(|part| [slash(), part.clone()]));
        }
        "query"
        | "queryParam"
        | "queryParams"
        | "queryParamIfPresent"
        | "build"
        | "encode"
        | "expand"
        | "buildAndExpand" => {}
        _ => return None,
    }
    Some(parts)
}
