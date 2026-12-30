//! What the variables of a file hold that name a queue or list keys.

use std::{cell::OnceCell, collections::HashMap};

use models::source_code::SourceSpan;
use tree_sitter::{Node, Tree};

use crate::extraction::{
    fields::{assigned_target, bound_name, descendants, field_text, has_annotation},
    message_edges::eventuate_tram::named_children,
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
        values.get(name.trim_start_matches("this."))?.as_deref()
    }

    fn all_values(&self) -> Values<'t> {
        let mut values = Values::new();
        for node in descendants(self.root) {
            let Some(target) = assigned_target(node).or_else(|| bound_name(node)) else {
                continue;
            };
            let target = self.text(target).trim_start_matches("this.");
            let name = target.split('[').next().unwrap_or(target);
            // An annotation or, for `String... keys`, a caller gives the value.
            let is_given = |parent: Node| {
                parent.kind() == "spread_parameter" || has_annotation(parent, self.code, |_| true)
            };
            let is_given = node.parent().is_some_and(is_given);
            let value = match node.kind() {
                "variable_declarator" if !is_given => "value",
                "assignment_expression" if field_text(node, "operator", self.code) == "=" => {
                    "right"
                }
                _ => "",
            };
            let known = values.entry(name).or_insert(Some(vec![]));
            match known {
                Some(known) if name == target && !value.is_empty() => {
                    known.extend(node.child_by_field_name(value));
                }
                _ => *known = None,
            }
        }
        values
    }

    fn text(&self, node: Node) -> &'t str {
        &self.code[node.byte_range()]
    }

    /// The name that the queue in the variable `queue` was declared with, empty if the server picks
    /// one: `queue = ch.queueDeclare().getQueue()`.
    pub fn queue(&self, queue: &str) -> Option<&'t str> {
        let values = self.values(queue)?.iter();
        let mut names = Vec::from_iter(values.map(|value| self.declared_queue(*value)));
        names.dedup();
        names.pop().filter(|_| names.is_empty())?
    }

    /// `"q"` for `ch.queueDeclare("q", ..).getQueue()`.
    fn declared_queue(&self, value: Node<'t>) -> Option<&'t str> {
        let declaration = value.child_by_field_name("object")?;
        let methods = [value, declaration].map(|call| field_text(call, "name", self.code));
        let arguments = declaration.child_by_field_name("arguments");
        let arguments = arguments.filter(|_| methods == ["getQueue", "queueDeclare"])?;
        let Some(name) = named_children(arguments).first().copied() else {
            return Some("");
        };
        // The same name can be another variable where the queue is read.
        let is_sure = |name| self.values(name).is_some_and(|values| values.len() == 1);
        let text = self.text(name);
        (name.kind() == "string_literal" || is_sure(text)).then_some(text)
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
        let list = match self.values(self.text(list)) {
            Some([value]) => *value,
            _ => list,
        };
        let [class, method] = ["object", "name"].map(|field| field_text(list, field, self.code));
        let items = match (list.kind(), class.rsplit('.').next(), method) {
            ("array_initializer", ..) => list,
            ("array_creation_expression", ..) => list.child_by_field_name("value")?,
            (_, Some("List" | "Set"), "of") | (_, Some("Arrays"), "asList") => {
                list.child_by_field_name("arguments")?
            }
            _ => return None,
        };
        let items = named_children(items).into_iter();
        Some(items.map(|item| self.text(item)).collect())
    }
}
