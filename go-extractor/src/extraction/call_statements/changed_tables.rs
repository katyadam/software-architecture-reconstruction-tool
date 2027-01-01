//! Lists and maps that code changes: their elements are not known any more.

use tree_sitter::Node;

use super::{Calls, loops::is_table};
use crate::extraction::{
    shared::{first_operand, node_text, operands},
    source_form::references_binding,
    struct_types::tables_set_in,
};

/// Functions that leave the elements of a list as they are, or only sort them.
const READERS: &[&str] = &["len", "cap", "append", "print", "println"];
const READING_PACKAGES: &[&str] = &["fmt", "log", "sort", "strings"];

impl Calls<'_> {
    /// `urls[0] = url` and `urls = other(urls)`; an append keeps the elements before it.
    pub(super) fn forget_changed(&mut self, statement: Node, pairs: &[(String, Node)]) {
        let code = self.code;
        for (name, value) in pairs {
            let is_append = node_text(*value, code).starts_with("append(");
            if !is_append && references_binding(*value, code, name) {
                self.forget_table(name);
            }
        }
        for name in tables_set_in(statement, code) {
            self.forget_table(name);
        }
    }

    /// `fill(urls)`, `fill(&urls)` and `fill(urls[1:])`
    pub(super) fn forget_passed(&mut self, function: &str, arguments: Option<Node>) {
        let package = function.split('.').next().unwrap_or_default();
        if READERS.contains(&function) || READING_PACKAGES.contains(&package) {
            return;
        }
        for argument in arguments.map_or(Vec::new(), operands) {
            let list = match argument.kind() {
                "unary_expression" | "slice_expression" => first_operand(argument),
                _ => None,
            };
            self.forget_table(node_text(list.unwrap_or(argument), self.code));
        }
    }

    fn forget_table(&mut self, name: &str) {
        for path in self.values.paths_mut() {
            if let Some(value) = path.scope.get_mut(name).filter(|value| is_table(value)) {
                *value = name.to_string();
            }
        }
    }
}
