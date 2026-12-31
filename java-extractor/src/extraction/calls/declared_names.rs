//! The types that the objects of calls are declared with: the innermost declaration that Java sees
//! at the call decides.

use std::collections::HashMap;

use models::ParsedCallStatement;
use statix::java::client_bases::CLIENTS;
use tree_sitter::{Node, Tree};

/// Nodes whose names are also seen behind them, up to the end of the node around.
const LEAKING: &[&str] = &[
    "local_variable_declaration",
    "formal_parameters",
    "formal_parameter",
    "inferred_parameters",
    "resource_specification",
    "resource",
    // `case 1: X x; case 2:` is one scope, unlike `case 1 -> { X x; }`.
    "switch_block_statement_group",
    "catch_formal_parameter",
    // `if (!(o instanceof X x)) return;`, `case X x ->` and `case P(X x) ->`.
    "instanceof_expression",
    "parenthesized_expression",
    "unary_expression",
    "binary_expression",
    "if_statement",
    "type_pattern",
    "record_pattern_component",
    "record_pattern_body",
    "record_pattern",
    "pattern",
    "switch_label",
];

/// Stands for all names that a superclass may declare.
const INHERITED: &str = "*";

/// Names with the types they are declared with, `None` if that is not written, like in `x -> ..`, or
/// not needed.
type Names<'c> = Vec<(&'c str, Option<&'c str>)>;

/// Gives the objects of `calls` that are plain names, fields of `this` or new objects the types
/// they are declared with in the file of `tree`.
pub(in crate::extraction) fn record(tree: &Tree, code: &str, calls: &mut [ParsedCallStatement]) {
    let mut scopes = Scopes {
        code,
        names: vec![],
        classes: vec![],
        found: HashMap::new(),
    };
    scopes.walk(tree.root_node());
    for call in calls {
        let span = (call.call_span.start_byte, call.call_span.end_byte);
        call.metadata.invoked_on = scopes.found.get(&span).map(|t| t.to_string());
    }
}

/// What is declared around the current node of a walk.
struct Scopes<'c> {
    code: &'c str,
    /// The innermost last.
    names: Names<'c>,
    /// The names of the classes, empty for an anonymous one, with their fields.
    classes: Vec<(&'c str, Names<'c>)>,
    /// The types of the objects, by the bytes of the call.
    found: HashMap<(u32, u32), &'c str>,
}

impl<'c> Scopes<'c> {
    fn walk(&mut self, node: Node) {
        let outer = self.names.len();
        let is_class = matches!(node.kind(), "class_body" | "interface_body" | "enum_body");
        if is_class {
            self.enter_class(node);
        }
        let is_loop = node.kind() == "enhanced_for_statement";
        if !is_loop {
            self.declare(node);
        }
        for child in node.named_children(&mut node.walk()) {
            // Neither the list of a loop nor what follows the block of a `try` sees the variable.
            if is_loop && node.child_by_field_name("body") == Some(child) {
                self.declare(node);
            } else if matches!(child.kind(), "catch_clause" | "finally_clause") {
                self.names.truncate(outer);
            }
            self.walk(child);
        }
        self.record_call(node);
        if is_class {
            self.classes.pop();
        }
        if !LEAKING.contains(&node.kind()) {
            self.names.truncate(outer);
        }
    }

    /// Adds the names that `node` itself declares.
    fn declare(&mut self, node: Node) {
        match node.kind() {
            "local_variable_declaration" => {
                let declared = self.variables(node);
                self.names.extend(declared);
            }
            "formal_parameter" | "enhanced_for_statement" | "resource" => {
                self.names.extend(self.variable(node, node));
            }
            // `(x, y) -> ..`
            "inferred_parameters" => {
                for name in node.named_children(&mut node.walk()) {
                    self.names.push((self.text(name), None));
                }
            }
            "lambda_expression" => {
                let parameter = node.child_by_field_name("parameters");
                let parameter = parameter.filter(|p| p.kind() == "identifier");
                self.names.extend(parameter.map(|p| (self.text(p), None)));
            }
            "catch_formal_parameter" | "instanceof_expression" => {
                let name = node.child_by_field_name("name");
                self.names.extend(name.map(|n| (self.text(n), None)));
            }
            "type_pattern" | "record_pattern_component" => {
                let name = node.named_child(node.named_child_count().saturating_sub(1) as u32);
                self.names.extend(name.map(|n| (self.text(n), None)));
            }
            _ => {}
        }
    }

    /// The variables that the declaration `node` lists.
    fn variables(&self, node: Node) -> Names<'c> {
        let mut cursor = node.walk();
        let declarators = node.children_by_field_name("declarator", &mut cursor);
        declarators.filter_map(|d| self.variable(node, d)).collect()
    }

    /// A variable with the type that `node` gives, for `var` that of the value of `declarator`.
    fn variable(&self, node: Node, declarator: Node) -> Option<(&'c str, Option<&'c str>)> {
        let name = self.text(declarator.child_by_field_name("name")?);
        let written = node.child_by_field_name("type").map(|t| self.text(t));
        if written != Some("var") {
            return Some((name, written));
        }
        // The value of a loop is a list.
        let value = declarator.child_by_field_name("value");
        let value = value.filter(|_| node.kind() != "enhanced_for_statement");
        Some((name, value.and_then(|v| self.type_of(v))))
    }

    fn enter_class(&mut self, body: Node) {
        let declaration = body.parent();
        let named = |field| declaration.and_then(|d| d.child_by_field_name(field));
        let mut fields = Vec::new();
        // The components of a record.
        if let Some(components) = named("parameters") {
            let mut cursor = components.walk();
            let components = components.named_children(&mut cursor);
            fields.extend(components.filter_map(|c| self.variable(c, c)));
        }
        for member in members(body) {
            if matches!(member.kind(), "field_declaration" | "constant_declaration") {
                fields.extend(self.variables(member));
            }
        }
        if named("superclass").is_some() {
            self.names.push((INHERITED, None));
        }
        self.names.extend(&fields);
        let name = named("name").map_or("", |name| self.text(name));
        self.classes.push((name, fields));
    }

    fn record_call(&mut self, node: Node) {
        if node.kind() != "method_invocation" {
            return;
        }
        let object = node.child_by_field_name("object");
        let name = node.child_by_field_name("name").map(|n| self.text(n));
        // `client.get().uri(url)` of a `WebClient`. Other calls return objects of other types.
        let object = object.map(|o| {
            if name == Some("uri") {
                first_object(o)
            } else {
                o
            }
        });
        // `WebClient.create(url).get().uri(path)`
        let class = object.map(|object| self.text(object));
        let class = class.filter(|c| name == Some("uri") && CLIENTS.contains(c));
        let datatype = object.and_then(|object| self.type_of(object));
        if let Some(datatype) = datatype.or(class) {
            let span = (node.start_byte() as u32, node.end_byte() as u32);
            self.found.insert(span, datatype);
        }
    }

    /// The type of a variable, of a field of `this` or of a class around, or of a new object.
    fn type_of(&self, node: Node) -> Option<&'c str> {
        match node.kind() {
            "identifier" => declared(&self.names, self.text(node)),
            "field_access" => {
                let object = self.text(node.child_by_field_name("object")?);
                let field = self.text(node.child_by_field_name("field")?);
                let mut classes = self.classes.iter().rev();
                let (_, fields) = match object {
                    "this" => classes.next(),
                    _ if self.names.iter().any(|(name, _)| *name == object) => None,
                    _ => classes.find(|(name, _)| *name == object),
                }?;
                declared(fields, field)
            }
            "object_creation_expression" => node.child_by_field_name("type").map(|t| self.text(t)),
            _ => None,
        }
    }

    fn text(&self, node: Node) -> &'c str {
        &self.code[node.byte_range()]
    }
}

fn declared<'c>(names: &Names<'c>, name: &str) -> Option<&'c str> {
    let mut names = names.iter().rev();
    names
        .find(|(known, _)| [name, INHERITED].contains(known))?
        .1
}

/// What the calls of a chain start at: `client` in `client.get()`.
fn first_object(mut object: Node) -> Node {
    while object.kind() == "method_invocation"
        && let Some(next) = object.child_by_field_name("object")
    {
        object = next;
    }
    object
}

/// The members of a type; an enum has them behind its constants.
fn members(body: Node) -> Vec<Node> {
    let mut found = Vec::new();
    for member in body.named_children(&mut body.walk()) {
        match member.kind() {
            "enum_body_declarations" => found.extend(members(member)),
            _ => found.push(member),
        }
    }
    found
}
