//! The fields of the structs of a project, and the values that code gives them.

use tree_sitter::Node;

use super::bindings::{Binding, assigned, binding, fields, names};
use super::project::{Place, Project, Source};
use super::types::Struct;
use crate::extraction::{
    shared::{node_text, operands, walk_named},
    struct_types::PACKAGE_VARIABLES,
};

impl<'a> Project<'a> {
    /// The declaration of `field` in a struct.
    pub(in crate::extraction) fn field(
        &'a self,
        holder: &Struct,
        field: &str,
    ) -> Option<Place<'a>> {
        let file = self.source(self.declaration(holder)?)?;
        let is = |node: Node, name: &str| node_text(node, &file.code) == name;
        let mut found = None;
        walk_named(file.tree.root_node(), &mut |node| {
            let of_holder = || {
                let spec = node.parent().and_then(|l| l.parent()?.parent());
                let name = spec.and_then(|s| s.child_by_field_name("name"));
                name.is_some_and(|name| is(name, &holder.name))
            };
            if node.kind() == "field_declaration"
                && names(node).iter().any(|name| is(*name, field))
                && of_holder()
            {
                found = Some(Place { node, file });
            }
        });
        found
    }

    /// Every value that code gives to `field` of a struct. `None` if one cannot be told, as in
    /// a literal without field names.
    pub(in crate::extraction) fn field_values(
        &'a self,
        holder: &Struct,
        field: &str,
    ) -> Option<Vec<Place<'a>>> {
        let mut found = Vec::new();
        let mut is_open = false;
        for at in self.files_seeing(&holder.dir) {
            let Some(file) = self.source(at) else {
                continue;
            };
            walk_named(file.tree.root_node(), &mut |node| {
                let place = Place { node, file };
                match self.written(place, holder, field) {
                    Written::Value(value) => found.push(place.at(value)),
                    Written::Unknown => is_open = true,
                    Written::Nothing => {}
                }
            });
        }
        (!is_open).then_some(found)
    }

    /// The struct that a list or map literal holds.
    fn element_type(&self, literal: Place) -> Option<Struct> {
        let datatype = literal.field("type")?;
        let element = datatype
            .field("element")
            .or_else(|| datatype.field("value"))?;
        let element = self.named_type(element.text(), literal.file)?;
        self.declaration(&element).map(|_| element)
    }

    /// What `place`, a literal or an assignment, gives to `field` of `holder`.
    fn written(&'a self, place: Place<'a>, holder: &Struct, field: &str) -> Written<'a> {
        let code = place.file.code.as_str();
        match place.node.kind() {
            "composite_literal" if self.type_of(place).as_ref() == Some(holder) => {
                let body = place.field("body").map(|b| operands(b.node));
                let elements = body.unwrap_or_default();
                let mut named = fields(elements.iter().copied(), code);
                match named.find(|(name, _)| *name == field) {
                    Some((_, value)) => Written::Value(value),
                    None if elements.iter().any(|e| e.kind() != "keyed_element") => {
                        Written::Unknown
                    }
                    None => Written::Nothing,
                }
            }
            "composite_literal" if self.lists(place, holder, field) => Written::Unknown,
            "assignment_statement" => self.assigned_to(place, holder, field),
            // `yaml.Unmarshal(text, &config)`
            "unary_expression" if place.text().starts_with('&') => {
                let operand = place.field("operand");
                // `flag.StringVar(&c.url, ..)`
                let of_field =
                    operand.filter(|o| o.field("field").is_some_and(|f| f.text() == field));
                let operand = of_field.and_then(|o| o.field("operand")).or(operand);
                let is_holder = operand.and_then(|o| self.type_of(o)).as_ref() == Some(holder);
                let is_literal = operand.is_some_and(|o| o.node.kind() == "composite_literal");
                match is_holder && !is_literal && self.is_library_argument(place) {
                    true => Written::Unknown,
                    false => Written::Nothing,
                }
            }
            _ => Written::Nothing,
        }
    }

    /// Whether `literal` has elements that can be a `holder` with `field`, but do not say so:
    /// `[]Backend{{URL: ..}}`, `Backends{{URL: ..}}`.
    fn lists(&self, literal: Place, holder: &Struct, field: &str) -> bool {
        let element = self.element_type(literal);
        let body = literal.field("body").map(|b| operands(b.node));
        let elements = body.unwrap_or_default().into_iter().filter_map(|e| {
            let value = e.child_by_field_name("value").unwrap_or(e);
            let value = operands(value).first().copied().unwrap_or(value);
            (value.kind() == "literal_value").then_some(value)
        });
        let code = literal.file.code.as_str();
        elements.into_iter().any(|e| match &element {
            Some(element) => element == holder,
            None => fields(operands(e).into_iter(), code).any(|(name, _)| name == field),
        })
    }

    /// What an assignment gives to `field` of `holder`.
    fn assigned_to(&'a self, statement: Place<'a>, holder: &Struct, field: &str) -> Written<'a> {
        let code = statement.file.code.as_str();
        let left = statement.field("left").map(|l| operands(l.node));
        for target in left.unwrap_or_default() {
            let target = statement.at(target);
            let is_field = target.field("field").is_some_and(|f| f.text() == field);
            let Some(operand) = target.field("operand").filter(|_| is_field) else {
                continue;
            };
            match self.type_of(operand) {
                Some(found) if found == *holder => {
                    return assigned(statement.node, target.text(), code)
                        .map_or(Written::Unknown, Written::Value);
                }
                None if is_item(operand.node, code) => return Written::Unknown,
                _ => {}
            }
        }
        Written::Nothing
    }

    /// Whether `place` is an argument of a call to no function of the project.
    fn is_library_argument(&'a self, place: Place<'a>) -> bool {
        let list = place.node.parent().filter(|p| p.kind() == "argument_list");
        let callee = list
            .and_then(|l| l.parent())
            .and_then(|call| place.at(call).field("function"));
        callee.is_some_and(|callee| {
            let of_project = callee.field("operand").and_then(|o| self.type_of(o));
            of_project.is_none() && self.function(callee).is_none()
        })
    }

    /// The fields of project structs that hold a `holder` or a pointer to it.
    pub(in crate::extraction) fn fields_of_type<'s>(
        &'a self,
        holder: &'s Struct,
    ) -> impl Iterator<Item = Place<'a>> + 's
    where
        'a: 's,
    {
        self.files_seeing(&holder.dir).flat_map(move |at| {
            let types = self.records[at].declared_types.constants.iter();
            let dir = self.source(at).map(Source::dir).unwrap_or_default();
            types
                .filter(|(name, _)| *name != PACKAGE_VARIABLES)
                .flat_map(move |(name, fields)| {
                    let own = Struct {
                        dir: dir.clone(),
                        name: name.clone(),
                    };
                    fields.iter().filter_map(move |(field, datatype)| {
                        let is_holder = datatype.ends_with(&holder.name)
                            && self.named_type(datatype, self.source(at)?).as_ref() == Some(holder);
                        self.field(&own, field).filter(|_| is_holder)
                    })
                })
        })
    }
}

/// An item of a list or map, or a variable of a loop: its type cannot be told.
fn is_item(operand: Node, code: &str) -> bool {
    match operand.kind() {
        "identifier" => matches!(
            binding(operand, code),
            Binding::Local {
                value: None,
                datatype: None
            } | Binding::Item(..)
        ),
        "selector_expression" => false,
        _ => true,
    }
}

enum Written<'a> {
    Value(Node<'a>),
    Unknown,
    Nothing,
}
