//! Whether a variable with several urls only starts the urls of requests. Anywhere else, as in a path,
//! a message or a call of another class, several values can mix, or hide what is known without them.

use models::{HttpMethod, ParsedCallStatement};
use statix::util::named_operands;
use tree_sitter::Node;

use crate::extraction::{
    fields::{bound_name, descendants, field_text},
    restcalls::identification::{
        client_types::ProjectTypes, spring::SpringIdentificationStrategy,
        strategy::IdentificationStrategy,
    },
};

/// Objects that only write their arguments to a log.
const LOGS: &[&str] = &["log", "logger", "system.err", "system.out"];

/// Clients that send the url that they get. Not one of the project with a similar name.
const CLIENTS: &[&str] = &["RestClient", "RestOperations", "RestTemplate", "WebClient"];

pub(super) struct Requests<'t> {
    code: &'t str,
    /// The bytes of the calls that send a request with a known HTTP method.
    sent: Vec<(u32, u32)>,
}

impl<'t> Requests<'t> {
    pub fn new(code: &'t str, calls: &[ParsedCallStatement]) -> Self {
        let clients = SpringIdentificationStrategy::with_project_types(ProjectTypes::new());
        let is_sent = |call: &&ParsedCallStatement| {
            let request = clients.identify_restcall(&call.metadata, "");
            let client = call.metadata.invoked_on.as_deref();
            client.is_some_and(|client| CLIENTS.contains(&client))
                && request.is_some_and(|request| request.http_method != HttpMethod::Unknown)
        };
        let sent = calls.iter().filter(is_sent).map(|call| &call.call_span);
        let sent = sent.map(|span| (span.start_byte, span.end_byte)).collect();
        Self { code, sent }
    }

    /// Does the variable `name` in `scope` only start urls or stand in a log? `names`: how many other
    /// variables can get it.
    pub fn start_with(&self, name: &str, scope: Node<'t>, names: usize) -> bool {
        let is_use = |n: &Node| {
            let is_field = |p: Node| p.child_by_field_name("field") == Some(*n);
            let is_declared = |by: Node| bound_name(by) == Some(*n);
            let is_other =
                is_declared(*n) || n.parent().is_some_and(|p| is_field(p) || is_declared(p));
            n.kind() == "identifier" && &self.code[n.byte_range()] == name && !is_other
        };
        let mut uses = descendants(scope).into_iter().filter(is_use);
        uses.all(|n| self.is_start(n, names))
    }

    /// Is the text around `part` one that `start_with` allows?
    fn is_start(&self, part: Node<'t>, names: usize) -> bool {
        let (mut text, mut is_first) = (part, true);
        while let Some(parent) = text.parent() {
            match parent.kind() {
                "parenthesized_expression" => {}
                "binary_expression" if field_text(parent, "operator", self.code) == "+" => {
                    is_first &= parent.child_by_field_name("left") == Some(text);
                }
                "argument_list" => {
                    let call = parent.parent().unwrap_or(parent);
                    let object = field_text(call, "object", self.code);
                    if is_first && matches!(object, "URI" | "java.net.URI") {
                        text = call;
                        continue;
                    }
                    let span = (call.start_byte() as u32, call.end_byte() as u32);
                    let is_url = named_operands(parent).first() == Some(&text);
                    let is_sent = is_first && is_url && self.sent.contains(&span);
                    return is_sent || LOGS.contains(&&*object.to_lowercase());
                }
                "variable_declarator" if is_first && names > 0 => {
                    let block = parent.parent().and_then(|declaration| declaration.parent());
                    let name = field_text(parent, "name", self.code);
                    return block.is_some_and(|block| self.start_with(name, block, names - 1));
                }
                _ => return false,
            }
            text = parent;
        }
        false
    }
}
