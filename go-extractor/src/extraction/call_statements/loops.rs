//! Loops over a list or map of texts: each element gives the variables of the loop its values, on
//! a path of its own.

use std::{collections::HashMap, iter::successors};

use models::Scope;
use tree_sitter::Node;

use super::{
    Calls,
    paths::{Element, MAX_ELEMENTS},
};
use crate::extraction::{
    package_constants::is_url_table,
    parse_go_tree,
    shared::{evaluate_expression_node, first_operand, node_text, operands},
    source_form::{assigned_value, bound_source, source_bindings},
};

impl Calls<'_> {
    /// Gives the variables of the loop with `clause` their values.
    pub(super) fn range(&mut self, clause: Node) {
        let Some((list, variables)) = header(clause, self.code) else {
            return;
        };
        let (name, assignments) = (node_text(list, self.code), self.assignments);
        let is_split = self.values.split(|path| {
            let text = bound_source(name, &path.scope);
            // Names in a list of the package are those of the package.
            let is_of_package = list.kind() == "identifier" && !path.is_new_since(0, name);
            if !is_of_package {
                return elements(&text, name, &variables, &path.scope);
            }
            let scope = || source_bindings(assignments, &Scope::Global);
            is_url_table(&text).then(|| elements(&text, name, &variables, &scope()))?
        });
        if let Some(variable) = variables.last().filter(|_| !is_split) {
            for path in self.values.paths_mut() {
                let value = evaluate_expression_node(list, self.code, &path.scope);
                path.scope.insert(variable.to_string(), value);
            }
        }
    }
}

/// The list and the variables of `for i, u := range urls`.
fn header<'t, 'c>(clause: Node<'t>, code: &'c str) -> Option<(Node<'t>, Vec<&'c str>)> {
    let variables = operands(clause.child_by_field_name("left")?).into_iter();
    let variables = variables.filter(|name| name.kind() == "identifier");
    let variables = variables.map(|name| node_text(name, code)).collect();
    Some((clause.child_by_field_name("right")?, variables))
}

/// The elements of `table`, the source of the list or map `name`; `None` if they are too many or
/// none has a text.
fn elements(
    table: &str,
    name: &str,
    variables: &[&str],
    scope: &HashMap<String, String>,
) -> Option<Vec<Element>> {
    if !is_table(table) {
        return None;
    }
    let code = format!("package p\nvar x = {table}");
    let tree = parse_go_tree(&code).ok()?;
    let mut nodes = successors(Some(tree.root_node()), |node| operands(*node).pop());
    let literal = nodes.find(|node| node.kind() == "composite_literal")?;
    let items = operands(literal.child_by_field_name("body")?);
    if items.is_empty() || items.len() > MAX_ELEMENTS {
        return None;
    }
    let part = |item: Node, name| {
        let part = item.child_by_field_name(name).and_then(first_operand);
        part.map(|part| assigned_value(part, &code, scope))
    };
    let element = |item: Node| {
        let value = || Some(assigned_value(first_operand(item)?, &code, scope));
        let value = part(item, "value").or_else(value)?;
        let key = part(item, "key").filter(|_| table.starts_with("map["));
        let first = variables.first()?;
        let mut element = vec![(format!("{name}[{first}]"), value.clone())];
        element.extend(key.map(|key| (first.to_string(), key)));
        element.extend(variables.get(1).map(|name| (name.to_string(), value)));
        Some(element)
    };
    let found: Vec<Element> = items.into_iter().map(element).collect::<Option<_>>()?;
    let mut values = found.iter().flatten().map(|(_, value)| value);
    values
        .any(|value| value.starts_with(['"', '`']))
        .then_some(found)
}

/// Is `value`, in source form, a list or a map?
pub(super) fn is_table(value: &str) -> bool {
    value.starts_with('[') || value.starts_with("map[")
}
