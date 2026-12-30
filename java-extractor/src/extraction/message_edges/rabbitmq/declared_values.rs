//! What the variables of a file hold that name a queue or list keys.

use std::cell::OnceCell;

use statix::strings::unquote;
use tree_sitter::{Node, Tree};

use crate::extraction::{
    fields::{assigned_target, bound_name, descendants},
    message_edges::{clean_java_value, eventuate_tram::named_children},
};

pub(super) struct Declared<'t> {
    pub root: Node<'t>,
    pub code: &'t str,
    nodes: OnceCell<Vec<Node<'t>>>,
}

impl<'t> Declared<'t> {
    pub fn new(tree: &'t Tree, code: &'t str) -> Self {
        Self {
            root: tree.root_node(),
            code,
            nodes: OnceCell::new(),
        }
    }

    /// The values that the file gives the variables called `name`, `None` if not all are known.
    fn values(&self, name: &str) -> Option<Vec<Node<'t>>> {
        let mut values = Vec::new();
        for node in self.nodes.get_or_init(|| descendants(self.root)) {
            let is_declared = bound_name(*node).is_some_and(|n| text(Some(n), self.code) == name);
            let target = text(assigned_target(*node), self.code);
            let target = target.trim_start_matches("this.");
            let changed = target.split('[').next() == Some(name);
            match node.kind() {
                "variable_declarator" if is_declared => {
                    values.extend(node.child_by_field_name("value"));
                }
                "assignment_expression" if target == name => {
                    let is_plain = text(node.child_by_field_name("operator"), self.code) == "=";
                    values.push(node.child_by_field_name("right").filter(|_| is_plain)?);
                }
                _ if is_declared || changed => return None,
                _ => {}
            }
        }
        Some(values)
    }

    /// The name of the queue that `queue`, a variable or a call, was declared with, empty if the
    /// server picks one: `ch.queueDeclare().getQueue()`.
    pub fn queue(&self, queue: &str) -> Option<String> {
        if unquote(queue).is_some() {
            return None;
        }
        if let Some(name) = declared_queue(queue) {
            return Some(name);
        }
        let values = self.values(queue)?.into_iter();
        let mut names = values.map(|value| declared_queue(text(Some(value), self.code)));
        let first = names.next()??;
        names
            .all(|name| name.as_ref() == Some(&first))
            .then_some(first)
    }
}

/// `"q"` for `ch.queueDeclare("q", ..).getQueue()`.
fn declared_queue(value: &str) -> Option<String> {
    let (_, arguments) = value.split_once("queueDeclare(")?;
    let arguments = arguments.strip_suffix(".getQueue()")?.trim_end();
    let name = arguments.split([',', ')']).next()?;
    Some(clean_java_value(name))
}

/// The source texts of the elements of `list`: an array, a call that makes a list, or a variable
/// that only ever holds one of them.
pub(super) fn elements<'t>(list: Node<'t>, declared: &Declared<'t>) -> Option<Vec<&'t str>> {
    let list = match list.kind() {
        "identifier" => match declared.values(text(Some(list), declared.code))?[..] {
            [value] => value,
            _ => return None,
        },
        _ => list,
    };
    let items = match list.kind() {
        "array_initializer" => list,
        "array_creation_expression" => list.child_by_field_name("value")?,
        "method_invocation" => {
            let class = text(list.child_by_field_name("object"), declared.code);
            let class = class.rsplit('.').next().unwrap_or(class);
            let method = text(list.child_by_field_name("name"), declared.code);
            let is_list = matches!(
                (class, method),
                ("List" | "Set", "of") | ("Arrays", "asList")
            );
            list.child_by_field_name("arguments").filter(|_| is_list)?
        }
        _ => return None,
    };
    let items = named_children(items).into_iter();
    Some(items.map(|item| text(Some(item), declared.code)).collect())
}

pub(super) fn text<'c>(node: Option<Node>, code: &'c str) -> &'c str {
    node.map_or("", |node| &code[node.byte_range()])
}
