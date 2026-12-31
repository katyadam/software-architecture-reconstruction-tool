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

/// Stands between the authority and the path that a lambda gives a request: the rest is that of the
/// base url. Twice if the path is not to be appended to that of the base url.
pub const ON_BASE: &str = "$|";

/// The builder that a lambda gets, with the base url of its client.
const CLIENT_BUILDER: &str = "$url";

/// The url that a chain of `UriComponentsBuilder` has so far.
#[derive(Default)]
struct Built {
    /// `url` of `fromHttpUrl(url)`, else nothing.
    start: Option<Expr>,
    is_on_base: bool,
    host: Option<Expr>,
    port: Option<Expr>,
    path: Vec<Expr>,
    /// Is the end of `path` a whole segment?
    is_segment: bool,
    is_replaced: bool,
}

/// The parts of the URL that `builder` has: `UriComponentsBuilder.fromHttpUrl(url).path("/a")`. The
/// query does not decide on the endpoint. `None` after any other call: it can change the URL.
pub(super) fn built(builder: &Expr) -> Option<Vec<Expr>> {
    let url = read(builder)?;
    let has_host = url.host.is_some();
    let mut parts = Vec::from_iter(url.start);
    parts.extend(literal("http://").filter(|_| has_host && !url.is_on_base));
    parts.extend(url.host);
    if let Some(port) = url.port.filter(|_| has_host || url.is_on_base) {
        parts.extend(literal(":").into_iter().chain([port]));
    }
    if url.is_on_base {
        parts.extend(literal(ON_BASE));
        parts.extend(literal(ON_BASE).filter(|_| url.is_replaced));
    } else if has_host && url.path.first().is_some_and(|path| !is_rooted(path)) {
        parts.extend(literal("/"));
    }
    parts.extend(url.path);
    Some(parts)
}

fn read(builder: &Expr) -> Option<Built> {
    let (name, object, args) = match builder {
        Expr::Var(name) if name == CLIENT_BUILDER => {
            let is_on_base = true;
            return Some(Built {
                is_on_base,
                ..Built::default()
            });
        }
        Expr::Call {
            name,
            receiver,
            args,
        } => (name.as_str(), receiver.as_deref()?, args),
        _ => return None,
    };
    let is_new = matches!(object, Expr::Var(class) if simple_name(class) == "UriComponentsBuilder");
    let start = match name {
        "fromHttpUrl" | "fromUriString" if is_new => Some(args.first()?.clone()),
        _ => None,
    };
    if start.is_some() || is_new && name == "newInstance" {
        return Some(Built {
            start,
            ..Built::default()
        });
    }
    let mut url = read(object)?;
    let is_open = url.start.is_none();
    match name {
        "path" => url.add_path(args.first()?)?,
        "pathSegment" => url.add_segments(args)?,
        // `null` is unknown here.
        "replacePath" if is_open && args.first() != Some(&Expr::Empty) => {
            (url.path, url.is_segment, url.is_replaced) = (vec![], false, true);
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
        if self.is_segment && !is_rooted(path) {
            self.path.extend(literal("/"));
        }
        // Without a slash, the text before it decides whether one is added.
        let is_unclear = self.start.is_some() && self.path.is_empty();
        let is_known = first_text(path).is_some() && !is_rooted(path);
        self.path.push(path.clone());
        self.is_segment = false;
        (!is_unclear || !is_known).then_some(())
    }

    /// `None` behind the query of the url that the chain starts with.
    fn add_segments(&mut self, segments: &[Expr]) -> Option<()> {
        let start = self.start.as_ref().and_then(first_text);
        start
            .is_none_or(|url| !url.contains(['?', '#']))
            .then_some(())?;
        for segment in segments {
            self.path
                .extend(literal("/").into_iter().chain([segment.clone()]));
        }
        self.is_segment = true;
        Some(())
    }
}

fn literal(text: &str) -> Option<Expr> {
    Some(Expr::Literal(text.to_string()))
}

fn is_rooted(path: &Expr) -> bool {
    first_text(path).is_some_and(|text| text.starts_with('/'))
}

/// `b -> b.path("/a").build()`, the url of a request of a Spring client, as the same calls of
/// [`CLIENT_BUILDER`]. `None` for all else, also if these can give another url.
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
        (name == Some(&code[start])).then(|| format!("{CLIENT_BUILDER}{calls}.toUriString()"))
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
