//! Spring HTTP clients as the text of their base url: `WebClient.create(url)` and
//! `builder.baseUrl(url).build()` read as `url`, so that a variable that holds one has that text.

use models::ir::ast::Stmt;
use tree_sitter::Node;

use super::{
    matcher::simple_name,
    parser::{parse_expr, with_expression},
};
use crate::util::{named_operands, node_text};

pub const CLIENTS: &[&str] = &["WebClient", "RestClient"];
pub const TYPES: &[&str] = &["WebClient", "RestClient", "RestTemplateBuilder"];
/// Calls that give a builder a base url.
const SETTERS: &[&str] = &["baseUrl", "rootUri"];

/// The base url that the call `node` gives a client or builder. `None` for all else, also for a
/// request of a client.
pub fn client_base<'t>(node: Node<'t>, source: &str) -> Option<Node<'t>> {
    let mut current = node;
    // The call on the result of the current one.
    let mut outer = "";
    while current.kind() == "method_invocation" {
        let name = &source[current.child_by_field_name("name")?.byte_range()];
        let object = current.child_by_field_name("object")?;
        // They give a client, which only `mutate()` makes a builder again.
        if matches!(name, "build" | "create") && !matches!(outer, "" | "mutate") {
            return None;
        }
        let class = simple_name(&source[object.byte_range()]);
        let sets_base = SETTERS.contains(&name) && !is_other_type(object, source);
        if sets_base || name == "create" && CLIENTS.contains(&class) {
            let arguments = named_operands(current.child_by_field_name("arguments")?);
            return arguments.first().filter(|_| arguments.len() == 1).copied();
        }
        outer = name;
        current = object;
    }
    None
}

/// `builder.baseUrl(url);`: the variable then has that text.
pub(super) fn change(node: Node, source: &str) -> Option<Stmt> {
    let call = node.named_child(0);
    let call = call.filter(|_| node.kind() == "expression_statement")?;
    let name = node_text(start_of(call), source).ok()?;
    let value = parse_expr(client_base(call, source)?, source).ok()?;
    Some(Stmt::Assignment { name, value })
}

/// The base url of the client `text`, as source text: that of the variable that it starts at, if
/// it does not give one itself.
pub fn client_base_text(text: &str) -> Option<String> {
    with_expression(text, |node, code| {
        let is_variable = |n: &Node| matches!(n.kind(), "identifier" | "field_access");
        let start = Some(start_of(node)).filter(is_variable);
        let base = client_base(node, code).or(start)?;
        let text = node_text(base, code).ok()?;
        let is_choice = base.kind() == "ternary_expression";
        Some(if is_choice { format!("({text})") } else { text })
    })
}

/// What the calls of the chain `node` start at.
fn start_of(node: Node) -> Node {
    let object = node.child_by_field_name("object");
    let object = object.filter(|_| node.kind() == "method_invocation");
    object.map_or(node, start_of)
}

/// Does the chain `node` start at a type or a new object that is no client of Spring?
fn is_other_type(node: Node, source: &str) -> bool {
    let start = start_of(node);
    let start = start.child_by_field_name("type").unwrap_or(start);
    let name = simple_name(&source[start.byte_range()]);
    name.starts_with(char::is_uppercase) && !TYPES.contains(&name)
}
