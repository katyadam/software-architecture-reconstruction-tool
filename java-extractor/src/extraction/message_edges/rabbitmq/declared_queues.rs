//! The names that queues in variables are declared with.

use tree_sitter::Node;

use crate::extraction::{
    fields::field_text, loops::declared_values::Declared,
    message_edges::eventuate_tram::named_children,
};

impl<'t> Declared<'t> {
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
}
