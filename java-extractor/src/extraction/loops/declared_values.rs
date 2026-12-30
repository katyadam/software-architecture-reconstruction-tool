//! What the variables of a file hold, also the elements of lists.

use std::{cell::OnceCell, collections::HashMap};

use models::source_code::SourceSpan;
use statix::util::named_operands;
use tree_sitter::{Node, Tree};

use crate::extraction::fields::{
    assigned_target, bound_name, descendants, field_text, has_annotation,
};

/// By name of the variable, `None` if not all its values are known.
type Values<'t> = HashMap<&'t str, Option<Vec<Node<'t>>>>;

pub(in crate::extraction) struct Declared<'t> {
    root: Node<'t>,
    pub code: &'t str,
    values: OnceCell<Values<'t>>,
}

impl<'t> Declared<'t> {
    pub fn new(tree: &'t Tree, code: &'t str) -> Self {
        let (root, values) = (tree.root_node(), OnceCell::new());
        Self { root, code, values }
    }

    /// The values that the file gives the variables called `name`.
    pub fn values(&self, name: &str) -> Option<&[Node<'t>]> {
        let values = self.values.get_or_init(|| self.all_values());
        values.get(name.trim_start_matches("this."))?.as_deref()
    }

    fn all_values(&self) -> Values<'t> {
        let mut values = Values::new();
        for node in descendants(self.root) {
            let target = assigned_target(node).or_else(|| bound_name(node));
            let Some(target) = target.or_else(|| self.changed_list(node)) else {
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

    /// `list` of `list.set(0, x)`: only that changes a list with a fixed number of elements.
    // ponytail: a method that gets the list can change it; that needs a look at what it does.
    fn changed_list(&self, node: Node<'t>) -> Option<Node<'t>> {
        let arguments = named_operands(node.child_by_field_name("arguments")?);
        // Not `text.replaceAll("a", "b")`.
        let change = (field_text(node, "name", self.code), arguments.len());
        let is_change = matches!(change, ("set", 2) | ("replaceAll", 1));
        node.child_by_field_name("object").filter(|_| is_change)
    }

    pub fn text(&self, node: Node) -> &'t str {
        &self.code[node.byte_range()]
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
            let (_, elements) = self.elements(each.child_by_field_name("value")?)?;
            let elements = elements.into_iter().map(|element| self.text(element));
            Some((field_text(each, "name", self.code), elements.collect()))
        });
        known.collect()
    }

    /// The elements of `list`, and where they are written. It is an array, a call that makes a list, a
    /// variable that only ever holds one of them, or a stream of it.
    pub fn elements(&self, list: Node<'t>) -> Option<(Node<'t>, Vec<Node<'t>>)> {
        let mut list = list;
        if let ("stream" | "parallelStream", object) = self.method(list) {
            let arguments = named_operands(list.child_by_field_name("arguments")?);
            list = match (object, &arguments[..]) {
                ("Arrays", [array]) => *array,
                (_, []) => list.child_by_field_name("object")?,
                _ => return None,
            };
        }
        if let Some([value]) = self.values(self.text(list)) {
            list = *value;
        }
        let items = match (list.kind(), self.method(list)) {
            ("array_initializer", _) => list,
            ("array_creation_expression", _) => list.child_by_field_name("value")?,
            (_, ("of", "List" | "Set" | "Stream") | ("asList", "Arrays")) => {
                list.child_by_field_name("arguments")?
            }
            _ => return None,
        };
        Some((list, named_operands(items)))
    }

    /// The name of the method that `call` runs and the last part of its object.
    fn method(&self, call: Node) -> (&'t str, &'t str) {
        let object = field_text(call, "object", self.code);
        let object = object.rsplit('.').next().unwrap_or(object);
        (field_text(call, "name", self.code), object)
    }
}
