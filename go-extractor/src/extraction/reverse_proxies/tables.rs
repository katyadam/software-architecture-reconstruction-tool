//! Tables of proxy targets, and the entry that the variables of a loop over one stand for.

use tree_sitter::Node;

use super::values::Unknown;
use crate::extraction::project_types::bindings::{
    Binding, assigned_in, binding, enclosing_declaration, fields, is_given_away, names,
};
use crate::extraction::project_types::project::{Place, Project};
use crate::extraction::shared::{first_operand, node_text, operands, walk_named};

/// What a condition stands in.
const CHOICES: &[&str] = &["if_statement", "switch_statement", "_case"];

/// An expression, and the callers that it is read with.
pub(super) type Value<'a> = Result<(Place<'a>, Vec<Place<'a>>), Unknown<'a>>;

/// Whether one of the callers is no call, but the chosen entry of a table.
pub(super) fn is_entry(caller: &Place) -> bool {
    matches!(caller.node.kind(), "keyed_element" | "literal_element")
}

impl<'a> Project<'a> {
    /// The key or value of the entry of `table` that is among `callers`.
    pub(super) fn item(
        &'a self,
        table: Place<'a>,
        is_key: bool,
        callers: &[Place<'a>],
        budget: usize,
    ) -> Value<'a> {
        let (literal, inside) = self.literal(table, callers, budget)?;
        let body = literal.field("body").unwrap_or(literal);
        let is_chosen = |caller: &&Place| caller.node.parent() == Some(body.node);
        let entry = match callers.iter().find(is_chosen) {
            Some(entry) => entry,
            None if chooses_entries(table) => return Err(Unknown::Value),
            None => return Err(Unknown::Entry(body)),
        };
        let part = entry.field(if is_key { "key" } else { "value" });
        let part = part.or((!is_key).then_some(*entry));
        let value = part.and_then(|part| first_operand(part.node));
        let value = value.ok_or(Unknown::Value)?;
        Ok((entry.at(value), inside))
    }

    /// The list, map or struct literal that `value` stands for.
    fn literal(&'a self, value: Place<'a>, callers: &[Place<'a>], budget: usize) -> Value<'a> {
        let budget = budget.checked_sub(1).ok_or(Unknown::Value)?;
        let part = |name| value.field(name).ok_or(Unknown::Value);
        let (next, callers) = match value.node.kind() {
            "composite_literal" | "literal_value" => return Ok((value, callers.to_vec())),
            "unary_expression" => (part("operand")?, callers.to_vec()),
            "identifier" => match self.value_of_name(value, callers, budget) {
                Err(Unknown::Caller) => return Err(Unknown::Table),
                found => found?,
            },
            "selector_expression" if self.is_import(part("operand")?) => {
                (self.imported_variable(value)?, Vec::new())
            }
            _ => return Err(Unknown::Value),
        };
        let is_set = self.is_set(value, value) || self.is_set(next, value);
        if is_set || is_given_away(value.node, &value.file.code) {
            return Err(Unknown::Value);
        }
        self.literal(next, &callers, budget)
    }

    /// The value of `route.target`, where `route` is an entry of a table.
    pub(super) fn field_of_entry(
        &'a self,
        selector: Place<'a>,
        callers: &[Place<'a>],
        budget: usize,
    ) -> Value<'a> {
        let part = |name| selector.field(name).ok_or(Unknown::Value);
        let (entry, inside) = self.literal(part("operand")?, callers, budget)?;
        let field = part("field")?.text();
        let function = enclosing_declaration(selector.node).unwrap_or(selector.node);
        let is_changed = !assigned_in(function, selector.text(), &selector.file.code).is_empty();
        let value = self.field_in(entry, field).filter(|_| !is_changed);
        Ok((value.ok_or(Unknown::Value)?, inside))
    }

    /// The value of `field` in `entry`, a struct literal in a table, also without field names.
    fn field_in(&'a self, entry: Place<'a>, field: &str) -> Option<Place<'a>> {
        let mut around = std::iter::successors(entry.node.parent(), Node::parent);
        let element = around.find(|n| n.kind() != "unary_expression")?;
        (element.kind() == "literal_element").then_some(())?;
        let table = entry.at(around.find(|n| n.kind() == "composite_literal")?);
        let elements = operands(entry.field("body").unwrap_or(entry).node);
        if elements.first()?.kind() == "keyed_element" {
            let mut named = fields(elements.into_iter(), &entry.file.code);
            return Some(entry.at(named.find(|(name, _)| *name == field)?.1));
        }
        let of_items = |list: Place<'a>| list.field("element").or(list.field("value"));
        let own = entry.field("type");
        let datatype = own.or_else(|| of_items(table.field("type")?))?;
        let list = match datatype.node.kind() {
            "struct_type" => datatype.at(first_operand(datatype.node)?),
            _ => {
                let declared = self.named_type(datatype.text(), datatype.file)?;
                let declaration = self.field(&declared, field)?;
                declaration.at(declaration.node.parent()?)
            }
        };
        let named = operands(list.node).into_iter().map(names);
        let mut names = named.flat_map(|n| if n.is_empty() { vec![list.node] } else { n });
        let at = names.position(|name| list.at(name).text() == field)?;
        Some(entry.at(first_operand(*elements.get(at)?)?))
    }

    /// Whether the package around `user` sets items of `table`: `routes["a"] = b`.
    fn is_set(&self, user: Place<'a>, table: Place<'a>) -> bool {
        let start = format!("{}[", table.field("field").unwrap_or(table).text());
        let dir = user.file.dir();
        let files = self.files_in(&dir).iter().filter_map(|at| self.source(*at));
        let mut files = files.filter(|file| !file.record.file_path.ends_with("_test.go"));
        let sets = |line: &str| line.trim_start().starts_with(&start) && line.contains("= ");
        files.any(|file| file.code.lines().any(sets))
    }
}

/// Whether a condition in the loop over `table`, no check for `nil` or `""`, tells entries apart.
fn chooses_entries<'a>(table: Place<'a>) -> bool {
    let code = table.file.code.as_str();
    let mut found = false;
    let body = table.node.parent().and_then(|clause| clause.next_sibling());
    walk_named(body.unwrap_or(table.node), &mut |node| {
        // `r := r`; broken code can have copies in a circle.
        let copied = |name: &Node<'a>| match binding(*name, code) {
            Binding::Local { value, .. } => value,
            _ => None,
        };
        let is_own = |name| matches!(binding(name, code), Binding::Item(t, _) if t == table.node);
        let mut names = std::iter::successors(Some(node), copied).take(8);
        if node.kind() == "identifier" && names.any(is_own) {
            let right = |n: &Node| n.child_by_field_name("right").map(|r| node_text(r, code));
            let is_check = |n: &Node| matches!(right(n), Some("nil" | "\"\""));
            let kinds = ["_expression", "expression_list"];
            let is_part = |n: &Node| kinds.iter().any(|k| n.kind().ends_with(k)) && !is_check(n);
            let around = std::iter::successors(node.parent(), Node::parent).find(|n| !is_part(n));
            found |= around.is_some_and(|n| CHOICES.iter().any(|k| n.kind().ends_with(k)));
        }
    });
    found
}
