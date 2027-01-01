//! Struct types of expressions, and the values that the fields of a struct get.

use tree_sitter::Node;

use super::bindings::{Binding, assigned, binding, fields, names};
use super::project::{Place, Project, Source};
use crate::extraction::{
    client_receivers::gives_builder,
    shared::{node_text, operands, walk_named},
    struct_types::PACKAGE_VARIABLES,
};

/// A type. Outside the project `dir` is the path of its package.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(in crate::extraction) struct Struct {
    pub(in crate::extraction) dir: String,
    pub(in crate::extraction) name: String,
    /// Of a library, and no interface: a pointer, a literal or what a function gives.
    pub(super) is_concrete: bool,
}

impl Struct {
    pub(super) fn in_package(dir: String, name: String) -> Self {
        Self {
            dir,
            name,
            is_concrete: false,
        }
    }
}

impl<'a> Project<'a> {
    /// Whether `name` stands for an imported package where it is used.
    pub(in crate::extraction) fn is_import(&self, name: Place) -> bool {
        // `import _ "x/broker"` leaves the name to a variable of the package.
        let is_variable = |at: &usize| {
            let variables = self.records[*at]
                .declared_types
                .constants
                .get(PACKAGE_VARIABLES);
            variables.is_some_and(|names| names.contains_key(name.text()))
        };
        name.node.kind() == "identifier"
            && !self.files_in(&name.file.dir()).iter().any(is_variable)
            && name.file.module_of(name.text()).is_some()
            && matches!(binding(name.node, &name.file.code), Binding::Outer)
    }

    /// The type that `datatype`, as written in `file`, names, or points to.
    pub(in crate::extraction) fn named_type(
        &self,
        datatype: &str,
        file: &Source,
    ) -> Option<Struct> {
        let is_pointer = datatype.starts_with('*');
        let datatype = datatype.trim_start_matches(['*', '&']);
        let Some((alias, name)) = datatype.split_once('.') else {
            return Some(Struct::in_package(file.dir(), datatype.to_string()));
        };
        if let Some(dir) = self.imported_dir(alias, file.record) {
            return Some(Struct::in_package(dir, name.to_string()));
        }
        Some(Struct {
            dir: file.module_of(alias)?.to_string(),
            name: name.to_string(),
            is_concrete: is_pointer,
        })
    }

    /// Index of the file that declares a struct.
    pub(super) fn declaration(&self, wanted: &Struct) -> Option<usize> {
        let files = self.files_in(&wanted.dir).iter().copied();
        let mut files = files.filter(|at| {
            let types = &self.records[*at].declared_types.constants;
            wanted.name != PACKAGE_VARIABLES && types.contains_key(&wanted.name)
        });
        let found = files.next();
        self.note_variants(files.next().is_some());
        found
    }

    /// The struct that `value` is, or points to.
    pub(in crate::extraction) fn type_of(&'a self, value: Place<'a>) -> Option<Struct> {
        let found = self.any_type_of(value)?;
        self.declaration(&found).map(|_| found)
    }

    /// The type of `value`, also one that is no struct or not of the project.
    pub(in crate::extraction) fn any_type_of(&'a self, value: Place<'a>) -> Option<Struct> {
        self.type_within(value, 16)
    }

    /// `budget`: most steps from one expression to the next.
    fn type_within(&'a self, value: Place<'a>, budget: usize) -> Option<Struct> {
        let budget = budget.checked_sub(1)?;
        let file = value.file;
        match value.node.kind() {
            "unary_expression" | "parenthesized_expression" => {
                let inner = operands(value.node).first().copied()?;
                self.type_within(value.at(inner), budget)
            }
            "composite_literal" => {
                self.named_type(&format!("*{}", value.field("type")?.text()), file)
            }
            "call_expression" => self.returned_type(value, budget),
            "identifier" => match binding(value.node, &file.code) {
                Binding::Parameter { datatype, .. }
                | Binding::Closure { datatype }
                | Binding::Receiver { datatype } => {
                    self.named_type(value.at(datatype).text(), file)
                }
                Binding::Local {
                    datatype: Some(datatype),
                    ..
                } => self.named_type(value.at(datatype).text(), file),
                Binding::Item(..) => None,
                Binding::Local { value: known, .. } => self.type_within(value.at(known?), budget),
                Binding::Outer => self.type_of_variable(&file.dir(), value.text(), budget),
            },
            "selector_expression" => {
                let (operand, field) = (value.field("operand")?, value.field("field")?.text());
                if self.is_import(operand) {
                    let dir = self.imported_dir(operand.text(), file.record);
                    let own = dir.and_then(|dir| self.type_of_variable(&dir, field, budget));
                    return own.or_else(|| self.named_type(value.text(), file));
                }
                let types = self.with_embedded(self.type_within(operand, budget)?);
                let declared = types.iter().find_map(|holder| {
                    let at = self.declaration(holder)?;
                    let fields = &self.records[at].declared_types.constants[&holder.name];
                    self.named_type(fields.get(field)?, self.source(at)?)
                });
                declared.or_else(|| types.into_iter().skip(1).find(|t| t.name == field))
            }
            _ => None,
        }
    }

    fn returned_type(&'a self, call: Place<'a>, budget: usize) -> Option<Struct> {
        let callee = call.field("function")?;
        if callee.text() == "new" {
            let datatype = call.arguments().first().copied()?;
            return self.named_type(datatype.text(), call.file);
        }
        let Some(function) = self.function(callee) else {
            return self.result_of_method(callee, budget);
        };
        let result = function.field("result")?;
        // The first of several results: `(*Config, error)`.
        let datatype = match result.node.kind() {
            "parameter_list" => {
                let first = operands(result.node).first().copied()?;
                result.at(first.child_by_field_name("type").unwrap_or(first))
            }
            _ => result,
        };
        self.named_type(datatype.text(), datatype.file)
    }

    /// The type that a call of `callee`, a method or a function of a library, gives.
    fn result_of_method(&'a self, callee: Place<'a>, budget: usize) -> Option<Struct> {
        let (operand, name) = (callee.field("operand")?, callee.field("field")?.text());
        if self.is_import(operand) {
            // `resty.New()`: not the type, but it tells the package. `lo.Must(b)` can give a `b` of
            // the project. Few steps, so that arguments of arguments do not multiply.
            let is_known = |value: Place<'a>| match value.node.kind() {
                "nil" | "int_literal" | "interpreted_string_literal" => true,
                _ => (self.type_within(value, budget / 4)).is_some_and(|t| t.is_concrete),
            };
            let call = callee.at(callee.node.parent()?);
            let is_sure = call.arguments().into_iter().all(is_known);
            let star = if is_sure { "*" } else { "" };
            return self.named_type(&format!("{star}{}()", callee.text()), callee.file);
        }
        let types = self.with_embedded(self.type_within(operand, budget)?);
        if let Some((at, method)) = types.iter().find_map(|t| self.method(t, name)) {
            let results = method.return_type.as_deref()?.trim_start_matches('(');
            // `(web *http.Client, err error)`
            let first = results.split([',', ')']).next()?;
            return self.named_type(first.split_whitespace().last()?, self.source(at)?);
        }
        types.into_iter().find(|holder| gives_builder(holder, name))
    }

    /// `start` and the types embedded in it, the nearest first.
    pub(in crate::extraction) fn with_embedded(&'a self, start: Struct) -> Vec<Struct> {
        let mut found = vec![start];
        let mut next = 0;
        while let Some(holder) = found.get(next).cloned() {
            next += 1;
            for (at, member) in self.members(&holder) {
                let embedded = self.source(at).and_then(|f| self.named_type(member, f));
                found.extend(embedded.filter(|t| !found.contains(t)));
            }
        }
        found
    }

    /// The embedded types and interface methods of a type, each with the index of its file.
    pub(in crate::extraction) fn members(&self, of: &Struct) -> Vec<(usize, &'a str)> {
        let files = self.files_in(&of.dir).iter().filter_map(|at| {
            let members = self.records[*at].declared_types.members.get(&of.name)?;
            Some(members.iter().map(|member| (*at, member.as_str())))
        });
        files.flatten().collect()
    }

    fn type_of_variable(&'a self, dir: &str, name: &str, budget: usize) -> Option<Struct> {
        let spec = self.package_variable(dir, name)?;
        match spec.field("type") {
            Some(datatype) => self.named_type(datatype.text(), spec.file),
            None => {
                let value = super::bindings::value(spec.node, name, &spec.file.code)?;
                self.type_within(spec.at(value), budget)
            }
        }
    }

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
                    let own = Struct::in_package(dir.clone(), name.clone());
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
