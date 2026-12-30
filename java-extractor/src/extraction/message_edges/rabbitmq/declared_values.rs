//! What the variables of a file hold that name a queue or list keys.

use std::{cell::OnceCell, collections::HashMap};

use models::source_code::SourceSpan;
use statix::strings::unquote;
use tree_sitter::{Node, Tree};

use crate::extraction::{
    fields::{assigned_target, bound_name, descendants, field_text},
    message_edges::{clean_java_value, eventuate_tram::named_children},
};

/// By name of the variable, `None` if not all its values are known.
type Values<'t> = HashMap<&'t str, Option<Vec<Node<'t>>>>;

pub(super) struct Declared<'t> {
    root: Node<'t>,
    code: &'t str,
    values: OnceCell<Values<'t>>,
}

impl<'t> Declared<'t> {
    pub fn new(tree: &'t Tree, code: &'t str) -> Self {
        let (root, values) = (tree.root_node(), OnceCell::new());
        Self { root, code, values }
    }

    /// The values that the file gives the variables called `name`.
    fn values(&self, name: &str) -> Option<&[Node<'t>]> {
        let values = self.values.get_or_init(|| self.all_values());
        values.get(name)?.as_deref()
    }

    fn all_values(&self) -> Values<'t> {
        let mut values = Values::new();
        for node in descendants(self.root) {
            let Some(target) = assigned_target(node).or_else(|| bound_name(node)) else {
                continue;
            };
            let target = self.text(target).trim_start_matches("this.");
            let name = target.split('[').next().unwrap_or(target);
            let value = match node.kind() {
                "variable_declarator" => Some(node.child_by_field_name("value")),
                "assignment_expression" if field_text(node, "operator", self.code) == "=" => {
                    Some(node.child_by_field_name("right"))
                }
                _ => None,
            };
            let known = values.entry(name).or_insert(Some(vec![]));
            match (known.as_mut(), value.filter(|_| name == target)) {
                (Some(known), Some(value)) => known.extend(value),
                _ => *known = None,
            }
        }
        values
    }

    fn text(&self, node: Node) -> &'t str {
        &self.code[node.byte_range()]
    }

    /// The name of the queue that `queue`, a variable or a call, was declared with, empty if the
    /// server picks one: `ch.queueDeclare().getQueue()`.
    pub fn queue(&self, queue: &str) -> Option<String> {
        if unquote(queue).is_some() {
            return None;
        }
        let mut names = match declared_queue(queue) {
            None => self
                .values(queue)?
                .iter()
                .map(|v| declared_queue(self.text(*v)))
                .collect(),
            name => vec![name],
        };
        names.dedup();
        names.pop().filter(|_| names.is_empty())?
    }

    /// The names of the elements in the loops around the call at `span`, with the source texts of
    /// these if they are known.
    pub fn loops_around(&self, span: &SourceSpan) -> Vec<(&'t str, Vec<&'t str>)> {
        let (start, end) = (span.start_byte as usize, span.end_byte as usize);
        let node = self.root.descendant_for_byte_range(start, end);
        let around = std::iter::successors(node, Node::parent);
        let around = around.take_while(|n| n.kind() != "class_body");
        let loops = around.filter(|n| n.kind() == "enhanced_for_statement");
        let known = loops.filter_map(|each| {
            let elements = self.elements(each.child_by_field_name("value")?)?;
            Some((field_text(each, "name", self.code), elements))
        });
        known.collect()
    }

    /// The elements of `list`: an array, a call that makes a list, or a variable that only ever
    /// holds one of them.
    fn elements(&self, list: Node<'t>) -> Option<Vec<&'t str>> {
        let list = match list.kind() {
            "identifier" => match self.values(self.text(list))? {
                [value] => *value,
                _ => return None,
            },
            _ => list,
        };
        let items = match list.kind() {
            "array_initializer" => list,
            "array_creation_expression" => list.child_by_field_name("value")?,
            "method_invocation" => {
                let [class, method] = ["object", "name"].map(|f| field_text(list, f, self.code));
                let class = class.rsplit('.').next().unwrap_or(class);
                let is_list = matches!(
                    (class, method),
                    ("List" | "Set", "of") | ("Arrays", "asList")
                );
                list.child_by_field_name("arguments").filter(|_| is_list)?
            }
            _ => return None,
        };
        let items = named_children(items).into_iter();
        Some(items.map(|item| self.text(item)).collect())
    }
}

/// `"q"` for `ch.queueDeclare("q", ..).getQueue()`.
fn declared_queue(value: &str) -> Option<String> {
    let (_, arguments) = value.split_once("queueDeclare(")?;
    let arguments = arguments.strip_suffix(".getQueue()")?;
    let name = arguments.split([',', ')']).next()?;
    Some(clean_java_value(name))
}
