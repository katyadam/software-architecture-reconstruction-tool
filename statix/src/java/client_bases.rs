//! Spring HTTP clients as the text of their base url: `WebClient.create(url)` and
//! `builder.baseUrl(url).build()` read as `url`, so that a variable that holds one has that text.

use models::ir::ast::Stmt;
use tree_sitter::Node;

use super::matcher::simple_name;
use super::parser::{parse_expr, with_expression};
use crate::util::{named_operands, node_text};

pub const CLIENTS: &[&str] = &["WebClient", "RestClient"];
pub const TYPES: &[&str] = &["WebClient", "RestClient", "RestTemplateBuilder"];

/// The base url that the call `node` gives a client or builder. `None` for all else, also for a
/// request of a client.
pub fn client_base<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    base_of(node, source, |n| is_client(n, source))
}

/// `is_client`: does this chain start at a client or builder?
fn base_of<'t>(node: Node<'t>, source: &str, is_client: impl Fn(Node) -> bool) -> Option<Node<'t>> {
    // `outer`: the call on the result of the current one.
    let (mut current, mut outer) = (node, "");
    while current.kind() == "method_invocation" {
        let name = part(current, "name", source);
        let object = current.child_by_field_name("object")?;
        // They give a client, which only `mutate()` makes a builder again.
        if matches!(name, "build" | "create") && !matches!(outer, "" | "mutate") {
            return None;
        }
        if matches!(name, "baseUrl" | "rootUri") && is_client(object)
            || name == "create" && is_made(current, source)
        {
            let arguments = named_operands(current.child_by_field_name("arguments")?);
            return arguments.first().filter(|_| arguments.len() == 1).copied();
        }
        (current, outer) = (object, name);
    }
    None
}

/// `builder.baseUrl(url)`, also in `c = builder.baseUrl(url).build()`: the builder then has that
/// text. A copy of it has not, and `rootUri` always gives one.
pub(super) fn change(node: Node, source: &str) -> Option<Stmt> {
    let last = node.named_child(node.named_child_count().checked_sub(1)? as u32)?;
    let value = last.child_by_field_name("value");
    let call = value.or(last.child_by_field_name("right")).unwrap_or(last);
    let value = parse_expr(client_base(call, source)?, source).ok()?;
    let name = node_text(start_of(call), source).ok()?;
    let first = part(start_of(call).parent()?, "name", source);
    let is_copy =
        matches!(first, "clone" | "mutate") || source[call.byte_range()].contains(".rootUri(");
    let is_changed = name.starts_with(char::is_lowercase) && !is_copy;
    is_changed.then_some(Stmt::Assignment { name, value })
}

/// The base url of the client `text`, as source text: that of the variable that it starts at, if
/// it does not give one itself.
pub fn client_base_text(text: &str) -> Option<String> {
    with_expression(text, |node, code| {
        let is_variable = |n: &Node| matches!(n.kind(), "identifier" | "field_access");
        let start = Some(start_of(node)).filter(is_variable);
        // In parentheses for a choice.
        let base = base_of(node, code, |_| true).map(|n| format!("({})", &code[n.byte_range()]));
        base.or_else(|| node_text(start?, code).ok())
    })
}

fn part<'s>(node: Node, field: &str, source: &'s str) -> &'s str {
    let part = node.child_by_field_name(field);
    part.map_or("", |n| &source[n.byte_range()])
}

/// What the calls of the chain `node` start at.
pub(super) fn start_of(node: Node) -> Node {
    let object = node.child_by_field_name("object");
    let object = object.filter(|_| node.kind() == "method_invocation");
    object.map_or(node, start_of)
}

/// Does the chain `node` start at `WebClient.create` or `WebClient.builder`?
pub(super) fn is_made(node: Node, source: &str) -> bool {
    let start = start_of(node);
    if let Some(class) = start.child_by_field_name("type") {
        return simple_name(&source[class.byte_range()]) == "RestTemplateBuilder";
    }
    let first = start.parent().map_or("", |call| part(call, "name", source));
    let class = simple_name(&source[start.byte_range()]);
    matches!(first, "builder" | "create") && CLIENTS.contains(&class)
}

/// Does the chain `node` start at a client: made there, or what `source` declares as one?
fn is_client(node: Node, source: &str) -> bool {
    let start = &source[start_of(node).byte_range()];
    let name = simple_name(start.split('(').next().unwrap_or(start));
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    let is_declared = source.match_indices(name).any(|(at, _)| {
        let is_whole = !source[at + name.len()..].starts_with(is_name);
        let before = source[..at].trim_end();
        let class = before.rsplit(|c| !is_name(c)).next().unwrap_or_default();
        let class = simple_name(class.strip_suffix(".Builder").unwrap_or(class));
        is_whole && before.len() < at && TYPES.contains(&class)
    });
    is_declared || is_made(node, source)
}
