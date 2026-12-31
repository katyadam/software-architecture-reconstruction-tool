//! Spring HTTP clients as the text of their base url: `WebClient.create(url)` and
//! `builder.baseUrl(url).build()` read as `url`, so that a variable that holds one has that text.

use models::ir::ast::Stmt;
use tree_sitter::Node;

use super::{
    matcher::simple_name,
    parser::{parse_expr, with_expression},
};
use crate::util::{named_operands, node_field_text, node_text};

pub const CLIENTS: &[&str] = &["WebClient", "RestClient"];
const TYPES: &[&str] = &["WebClient", "RestClient", "RestTemplateBuilder"];
/// Calls that give a builder a base url.
const SETTERS: &[&str] = &["baseUrl", "rootUri"];
/// Calls whose result has the base url of their object.
const KEEPERS: &[&str] = &["build", "clone", "mutate"];

/// The base url of the client or builder that the call `node` gives, or the variable of another
/// one with the same. `None` for all else, also for a request of a client.
pub fn client_base<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    // Else `x.build()` can be anything.
    base_of(node, source, || TYPES.iter().any(|t| source.contains(t)))
}

/// `builder.baseUrl(url);`: the variable then has that text.
pub(super) fn change(node: Node, source: &str) -> Option<Stmt> {
    let call = node.named_child(0);
    let call = call.filter(|_| node.kind() == "expression_statement")?;
    let name = node_text(start_of(call)?, source).ok()?;
    let value = parse_expr(client_base(call, source)?, source).ok()?;
    Some(Stmt::Assignment { name, value })
}

/// The base url, as source text, of the client that `text` is.
pub fn client_base_text(text: &str) -> Option<String> {
    with_expression(text, |node, code| {
        let base = match node.kind() {
            "method_invocation" => base_of(node, code, || true)?,
            "identifier" | "field_access" => node,
            _ => return None,
        };
        node_text(base, code).ok()
    })
}

fn base_of<'t>(node: Node<'t>, source: &str, has_clients: impl Fn() -> bool) -> Option<Node<'t>> {
    let mut current = node;
    // The call on the result of the current one.
    let mut outer = String::new();
    let mut only_keeps = true;
    while current.kind() == "method_invocation" {
        let name = node_field_text(current, "name", source).ok()?;
        let object = current.child_by_field_name("object")?;
        let arguments = named_operands(current.child_by_field_name("arguments")?);
        if SETTERS.contains(&name.as_str()) {
            let is_base = arguments.len() == 1 && !is_other_type(object, source);
            return arguments.first().filter(|_| is_base).copied();
        }
        // They give a client, which only `mutate()` makes a builder again.
        let is_client = matches!(name.as_str(), "build" | "create");
        if is_client && !matches!(outer.as_str(), "" | "mutate") {
            return None;
        }
        if name == "create" {
            let class = node_text(object, source).ok()?;
            let is_base = CLIENTS.contains(&simple_name(&class)) && arguments.len() == 1;
            return arguments.first().filter(|_| is_base).copied();
        }
        only_keeps &= KEEPERS.contains(&name.as_str());
        outer = name;
        current = object;
    }
    let is_variable = matches!(current.kind(), "identifier" | "field_access");
    // All calls on `mutate()` are those of a builder.
    let is_same = only_keeps || outer == "mutate";
    (is_variable && is_same && current != node && has_clients()).then_some(current)
}

/// What the calls of the chain `node` start at.
fn start_of(mut node: Node) -> Option<Node> {
    while node.kind() == "method_invocation" {
        node = node.child_by_field_name("object")?;
    }
    Some(node)
}

/// Does the chain `node` start at a type or a new object that is no client of Spring?
fn is_other_type(node: Node, source: &str) -> bool {
    let start = start_of(node);
    let start = start.map(|n| n.child_by_field_name("type").unwrap_or(n));
    let name = start.and_then(|n| node_text(n, source).ok());
    let name = name.as_deref().map(simple_name).unwrap_or_default();
    name.starts_with(char::is_uppercase) && !TYPES.contains(&name)
}
