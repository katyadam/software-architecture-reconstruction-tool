//! Methods as values: `handle(client.Login)`, `login := client.Login`.

use std::cell::OnceCell;
use std::path::Path;

use models::{ParsedCallStatement, Scope, ir::project::TypedFileRecord};
use tree_sitter::{Node, Tree};

use crate::extraction::{
    parse_go_tree,
    project_types::bindings::{Binding, binding},
    shared::{node_text, operands},
    source_form::source_bindings,
};

/// Receiver and name of an exported method: `s.client` and `Login` of `s.client.Login`.
pub(super) fn method_value(text: &str) -> Option<(&str, &str)> {
    let (receiver, method) = text.rsplit_once('.')?;
    let is_name = method.chars().all(|c| c.is_alphanumeric() || c == '_');
    (is_name && method.starts_with(char::is_uppercase)).then_some((receiver, method))
}

/// Variables that have each other as values, at most.
const MAX_ALIASES: usize = 4;

/// Where a client comes from, as written.
pub(super) enum Client {
    /// `pb.NewUsersClient(conn)`
    Value(String),
    /// `pb.UsersClient`
    Type(String),
    /// `s.users`, with the receiver or a parameter `s`.
    Field(String),
}

/// The syntax tree of a file, parsed when needed.
pub(super) struct Syntax<'a, R> {
    file: &'a TypedFileRecord,
    read: R,
    parsed: OnceCell<Option<(String, Tree)>>,
}

impl<'a, R: Fn(&Path) -> Option<String>> Syntax<'a, R> {
    pub(super) fn new(file: &'a TypedFileRecord, read: R) -> Self {
        let parsed = OnceCell::new();
        Self { file, read, parsed }
    }

    /// Receiver and name of the method that is argument `index` of `call`, or that `call` runs
    /// by a variable. The lexical scopes tell the receiver: closures, loops and blocks can
    /// declare a name again.
    pub(super) fn method(
        &self,
        index: Option<usize>,
        call: &ParsedCallStatement,
    ) -> Option<(Client, &str)> {
        let parsed = self.parsed.get_or_init(|| {
            let code = (self.read)(Path::new(&self.file.file_path))?;
            let tree = parse_go_tree(&code).ok()?;
            Some((code, tree))
        });
        let (code, tree) = parsed.as_ref()?;
        let (start, end) = (call.call_span.start_byte, call.call_span.end_byte);
        let node = tree.root_node();
        let node = node.descendant_for_byte_range(start as usize, end as usize)?;
        let value = match index {
            None => node.child_by_field_name("function")?,
            Some(index) => match node.child_by_field_name("arguments") {
                Some(arguments) => *operands(arguments).get(index)?,
                // `channel <- client.Login`
                None => node.child_by_field_name("value")?,
            },
        };
        let method = value_of(value, code)?;
        let name = node_text(method.child_by_field_name("field")?, code);
        let receiver = method.child_by_field_name("operand")?;
        Some((self.client(receiver, code)?, name))
    }

    fn client(&self, receiver: Node, code: &str) -> Option<Client> {
        let value = value_of(receiver, code)?;
        let text = |node| node_text(node, code).to_string();
        if value.kind() == "call_expression" {
            return Some(Client::Value(text(value)));
        }
        let Some(holder) = value.child_by_field_name("operand") else {
            return match binding(value, code) {
                Binding::Closure { datatype }
                | Binding::Parameter { datatype, .. }
                | Binding::Local {
                    datatype: Some(datatype),
                    ..
                } => Some(Client::Type(text(datatype))),
                Binding::Outer => {
                    let globals = source_bindings(&self.file.assignments, &Scope::Global);
                    globals.get(&text(value)).cloned().map(Client::Value)
                }
                _ => None,
            };
        };
        let is_known = matches!(
            binding(holder, code),
            Binding::Parameter { .. } | Binding::Receiver { .. }
        );
        is_known.then(|| Client::Field(text(value)))
    }
}

/// The only value of the variable `node`, or `node` itself.
fn value_of<'a>(node: Node<'a>, code: &str) -> Option<Node<'a>> {
    let only_value = |node: &Node<'a>| match (node.kind(), binding(*node, code)) {
        ("identifier", Binding::Local { value, .. }) => value,
        _ => None,
    };
    std::iter::successors(Some(node), only_value)
        .take(MAX_ALIASES)
        .last()
}

#[cfg(test)]
mod tests {
    use models::ir::project::TypedFileRecord;

    use super::method_value;
    use crate::extraction::{extract_syntactic, identify, resolve_project_message_edges};

    /// Destinations in a function with the client `c` as a parameter and `body`.
    fn destinations(name: &str, body: &str) -> Vec<String> {
        let code = format!(
            "package main\nimport pb \"shop/pb\"\nvar shop = pb.NewShopClient(conn)\n\
             func routes(c pb.UsersClient) {{\n{body}\n}}\n\
             func main() {{ routes(pb.NewUsersClient(conn)) }}\n"
        );
        let dir = std::env::temp_dir().join(format!("method-values-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temporary directory");
        let path = dir.join("main.go");
        std::fs::write(&path, &code).expect("temporary file");
        let record = extract_syntactic(&code, &path.to_string_lossy()).expect("Go source parses");
        let mut files = [TypedFileRecord::from(record)];
        identify(&mut files[0]);
        resolve_project_message_edges(&mut files);
        std::fs::remove_dir_all(&dir).expect("temporary directory");
        let edges = files[0].raw_message_edges.iter();
        edges.map(|e| e.destination.clone()).collect()
    }

    #[test]
    fn passed_method_is_an_rpc() {
        let login = |body| assert_eq!(destinations("passed", body), ["Users/Login"], "{body}");
        login("handle(c.Login)");
        login("login := c.Login\nlogin(ctx)");
        login("login := c.Login\nhandle(login)");
        login("d := c\nhandle(d.Login)");
        login("c = traced(c)\nhandle(c.Login)");
        login("calls <- c.Login");
        login("wrap(c.Login, func(c *Item) { show(c) })");
        assert_eq!(destinations("passed", "handle(shop.List)"), ["Shop/List"]);
        assert!(destinations("passed", "handle(c, other.Login)").is_empty());
    }

    #[test]
    fn name_stands_for_the_variable_in_scope() {
        let none = |body| assert!(destinations("scope", body).is_empty(), "{body}");
        none("each(func(c *Item) { show(c.Name) })");
        none("each(func(c *Item) { name := c.Name; show(name) })");
        none("each(func(c *Item) { names <- c.Name })");
        none("for _, c := range items { show(c.Name) }");
        none("dial(shops.Address)\nshops := pb.NewShopClient(conn)");
        let body = "if a {\nc := pb.NewUsersClient(conn)\nhandle(c.Login)\n} else {\n\
                    c := pb.NewShopClient(conn)\nhandle(c.List)\n}";
        assert_eq!(destinations("scope", body), ["Users/Login", "Shop/List"]);
        let body = "each(func(shop pb.UsersClient) { handle(shop.Login) })";
        assert_eq!(destinations("scope", body), ["Users/Login"]);
    }

    #[test]
    fn only_exported_names_are_methods() {
        assert_eq!(method_value("s.client.Login"), Some(("s.client", "Login")));
        for text in [
            "login",
            "c.login",
            "pb.NewUsersClient(conn)",
            "\"a.B\"",
            "1.5",
        ] {
            assert_eq!(method_value(text), None, "{text}");
        }
    }
}
