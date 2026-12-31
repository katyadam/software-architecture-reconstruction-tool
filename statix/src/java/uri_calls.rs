//! Calls of `URI`, `URL` and `UriComponentsBuilder` as the text of the URL that they give.

use models::ir::ast::Expr;
use tree_sitter::Node;

use super::{
    client_bases::start_of,
    matcher::simple_name,
    parser::{first_operand, parse_expression, with_expression},
};
use crate::{
    expr::{CONCAT_CALL, is_text},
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

/// The url that a chain of `UriComponentsBuilder` has so far.
#[derive(Default)]
struct Built {
    /// `url` of `fromHttpUrl(url)`; `newInstance()` has none.
    start: Option<Expr>,
    host: Option<Expr>,
    port: Option<Expr>,
    path: Vec<Expr>,
    /// Is the end of `path` a whole segment?
    is_segment: bool,
}

/// The parts of the URL that `builder` has: `UriComponentsBuilder.fromHttpUrl(url).path("/a")`. The
/// query does not decide on the endpoint. `None` after any other call: it can change the URL.
pub(super) fn built(builder: &Expr) -> Option<Vec<Expr>> {
    let Built {
        start,
        host,
        port,
        path,
        ..
    } = read(builder)?;
    let text = |text: &str| Expr::Literal(text.to_string());
    let is_rooted = |part: &Expr| first_text(part).map(|text| text.starts_with('/'));
    let mut parts = Vec::from_iter(start);
    // Else a path that starts with an unknown part could be a full url.
    let needs_slash = parts.is_empty()
        && path.first().is_some_and(|first| {
            is_rooted(first).is_none_or(|is_rooted| !is_rooted && host.is_some())
        });
    parts.extend(host.into_iter().flat_map(|host| [text("http://"), host]));
    if !parts.is_empty() {
        parts.extend(port.into_iter().flat_map(|port| [text(":"), port]));
    }
    parts.extend(needs_slash.then(|| text("/")));
    parts.extend(path);
    Some(parts)
}

fn read(builder: &Expr) -> Option<Built> {
    let (name, object, args) = match builder {
        Expr::Call {
            name,
            receiver,
            args,
        } => (name.as_str(), receiver.as_deref()?, args),
        _ => return None,
    };
    let is_new = matches!(object, Expr::Var(class) if simple_name(class) == "UriComponentsBuilder");
    match name {
        "fromHttpUrl" | "fromUriString" if is_new => {
            let start = Some(args.first()?.clone());
            return Some(Built {
                start,
                ..Built::default()
            });
        }
        "newInstance" if is_new => return Some(Built::default()),
        _ => {}
    }
    let mut url = read(object)?;
    let is_open = url.start.is_none();
    match name {
        "path" => url.add_path(args.first()?)?,
        "pathSegment" => {
            let slash = Expr::Literal("/".to_string());
            let segments = args.iter().flat_map(|arg| [slash.clone(), arg.clone()]);
            url.path.extend(segments);
            url.is_segment = true;
        }
        "replacePath" if is_open => {
            url.path.clear();
            url.is_segment = false;
            url.add_path(args.first()?)?;
        }
        "host" if is_open => url.host = args.first().cloned(),
        "port" if is_open => url.port = args.first().cloned(),
        "scheme" if is_open => {}
        "build" | "encode" | "expand" | "buildAndExpand" | "fragment" => {}
        query if query.starts_with("query") || query.starts_with("replaceQuery") => {}
        _ => return None,
    }
    Some(url)
}

impl Built {
    fn add_path(&mut self, path: &Expr) -> Option<()> {
        let has_slash = first_text(path).map(|text| text.starts_with('/'));
        if self.is_segment && has_slash != Some(true) {
            self.path.push(Expr::Literal("/".to_string()));
        }
        // Without a slash, the text before it decides whether one is added.
        let is_clear = has_slash != Some(false) || self.start.is_none() || !self.path.is_empty();
        self.path.push(path.clone());
        self.is_segment = false;
        is_clear.then_some(())
    }
}

/// `b -> b.path("/a").build()`, the url of a request of a Spring client, as the same calls of
/// `UriComponentsBuilder`. `None` for all else, also if these can give another url.
pub fn lambda_url(text: &str) -> Option<String> {
    // Spares the others the parser.
    text.contains("->").then_some(())?;
    let chain = with_expression(text, |lambda, code| {
        let parameters = &code[lambda.child_by_field_name("parameters")?.byte_range()];
        let mut body = lambda.child_by_field_name("body")?;
        if body.kind() == "block" {
            let statements = named_operands(body);
            let [only] = statements[..] else { return None };
            let is_return = only.kind() == "return_statement";
            body = first_operand(only).filter(|_| is_return)?;
        }
        let start = start_of(body).byte_range();
        // The last word of `(UriBuilder b)`.
        let name = parameters.trim_end_matches(')').trim_end();
        let name = name.rsplit([' ', '(']).next();
        let calls = &code[start.end..body.end_byte()];
        (name == Some(&code[start]))
            .then(|| format!("UriComponentsBuilder.newInstance(){calls}.toUriString()"))
    })?;
    parse_expression(&chain).filter(is_text).map(|_| chain)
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
