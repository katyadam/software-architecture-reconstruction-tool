//! Which objects a Java file sends with a RabbitMQ client.

use models::ir::syntax::SentObject;
use tree_sitter::{Node, Tree};

use super::{
    eventuate_tram::named_children,
    variable_types::{DeclaredTypes, function_scope_hash},
};
use crate::extraction::{enclosing_lookup::get_hashed_node_value, fields::descendants};

const SPRING: &str = "org.springframework.amqp";
const CLIENT: &str = "com.rabbitmq.client";
const CLIENTS: &[(&str, &str)] = &[
    ("RabbitTemplate", SPRING),
    ("AsyncRabbitTemplate", SPRING),
    ("RabbitMessagingTemplate", SPRING),
    ("AmqpTemplate", SPRING),
    ("RabbitOperations", SPRING),
    ("AmqpOperations", SPRING),
    ("Channel", CLIENT),
];
const SENDS: &[&str] = &[
    "convertAndSend",
    "convertSendAndReceive",
    "convertSendAndReceiveAsType",
    "send",
    "sendAndReceive",
    "basicPublish",
];
/// What the source of each file with such a client contains.
const HINTS: &[&str] = &["abbit", "mqp"];
/// Types that do not tell what is sent: the value of the variable does.
pub(super) const CARRIERS: &[&str] = &["Object", "String", "byte[]", "var", "Message"];
/// Methods that write their object, by the start of their name.
const CONVERSIONS: &[&str] = &["toJson", "toString", "toByte", "getBytes"];
/// Types of arguments after the message.
const OPTIONS: &[&str] = &[
    "MessagePostProcessor",
    "CorrelationData",
    "ParameterizedTypeReference",
];
const ANY: &str = "Object";

/// Is `method` like `toJson` in `event.toJson()`?
pub(super) fn converts(method: &str) -> bool {
    CONVERSIONS.iter().any(|name| method.starts_with(name))
}

/// The objects that the RabbitMQ sends in `code` take as message, once per type.
pub(crate) fn sent(tree: &Tree, code: &str) -> Vec<SentObject> {
    if !HINTS.iter().any(|hint| code.contains(hint)) {
        return Vec::new();
    }
    let declared = DeclaredTypes::from_tree(tree.root_node(), code);
    let mut sent = Vec::new();
    for call in descendants(tree.root_node()) {
        let Some((function, message)) = message(call, code, &declared) else {
            continue;
        };
        let mut objects = Objects {
            code,
            declared: &declared,
            function,
            variables: Vec::new(),
            sent: Vec::new(),
        };
        objects.read(message);
        for object in objects.sent {
            if !sent.contains(&object) {
                sent.push(object);
            }
        }
    }
    sent
}

/// The function around `call` and the message argument, if `call` sends with a client.
fn message<'t>(
    call: Node<'t>,
    code: &str,
    declared: &DeclaredTypes,
) -> Option<(Node<'t>, Node<'t>)> {
    if call.kind() != "method_invocation" {
        return None;
    }
    let text = |field| Some(&code[call.child_by_field_name(field)?.byte_range()]);
    let method = text("name").filter(|name| SENDS.contains(name))?;
    let scope = function_scope_hash(call, code);
    let object = text("object")?;
    let types = declared.variable_types(object, scope.as_deref());
    // An inherited `rabbitTemplate` has its type in another file. Only a channel has `basicPublish`.
    let is_named = || {
        let tells = method == "basicPublish" || HINTS.iter().any(|hint| object.contains(hint));
        types.is_empty() && tells
    };
    if !types.iter().any(|t| declared.names_one_of(t, CLIENTS)) && !is_named() {
        return None;
    }
    let arguments = named_children(call.child_by_field_name("arguments")?);
    let last = arguments.len().checked_sub(1)?;
    // `[exchange,] [key,] message [, post processor] [, ..]`, but the body is always last.
    let at = if method == "basicPublish" {
        last
    } else {
        last.min(2)
    };
    let is_option = |n: &Node| {
        let created = n.child_by_field_name("type").map(|t| &code[t.byte_range()]);
        let declared = declared.variable_types(&code[n.byte_range()], scope.as_deref());
        let mut types = created.into_iter().chain(declared);
        matches!(n.kind(), "lambda_expression" | "method_reference")
            || types.any(|t| OPTIONS.iter().any(|option| t.starts_with(option)))
    };
    let message = arguments[..=at].iter().rev().find(|n| !is_option(n))?;
    // The outermost one: an anonymous class sees the variables of the method around it.
    let around = std::iter::successors(call.parent(), |n| n.parent());
    let is_function =
        |n: &Node| matches!(n.kind(), "method_declaration" | "constructor_declaration");
    Some((around.filter(is_function).last()?, *message))
}

struct Objects<'t, 'c> {
    code: &'c str,
    declared: &'c DeclaredTypes,
    function: Node<'t>,
    /// The variables that were read.
    variables: Vec<&'c str>,
    sent: Vec<SentObject>,
}

impl<'t, 'c> Objects<'t, 'c> {
    fn text(&self, node: Node) -> &'c str {
        &self.code[node.byte_range()]
    }

    /// Adds the objects that the value of `node` is made of, as in `mapper.write(event)`.
    fn read(&mut self, node: Node<'t>) {
        match node.kind() {
            "identifier" | "field_access" => return self.variable(self.text(node)),
            "lambda_expression" | "class_body" => return,
            "object_creation_expression" | "cast_expression" => {
                if let Some(class) = node.child_by_field_name("type") {
                    self.add(self.text(class), None);
                }
            }
            "method_invocation" => {
                let arguments = node.child_by_field_name("arguments").map(named_children);
                let arguments = arguments.unwrap_or_default();
                let name = node.child_by_field_name("name").map(|n| self.text(n));
                let object = node.child_by_field_name("object");
                // `event.toJson()`, but not `event.id()` or the `mapper` of `mapper.write(event)`.
                let is_source =
                    |o: &Node| name.is_some_and(converts) || o.kind() == "method_invocation";
                let object = object.filter(is_source);
                return arguments
                    .into_iter()
                    .chain(object)
                    .for_each(|n| self.read(n));
            }
            _ => {}
        }
        named_children(node).into_iter().for_each(|n| self.read(n));
    }

    /// Adds the types that `name` is declared with, cast to or tested for.
    fn variable(&mut self, name: &'c str) {
        if self.variables.contains(&name) {
            return;
        }
        self.variables.push(name);
        let mut is_local = false;
        for node in descendants(self.function) {
            let is_name = |field| {
                let child = node.child_by_field_name(field);
                child.is_some_and(|n| self.text(n) == name)
            };
            let class = |field| node.child_by_field_name(field).map(|n| self.text(n));
            match node.kind() {
                "formal_parameter" if is_name("name") => {
                    is_local = true;
                    let own = self.function.child_by_field_name("parameters");
                    let position = own
                        .map(named_children)
                        .and_then(|p| p.iter().position(|p| *p == node));
                    self.add(class("type").unwrap_or_default(), position);
                }
                "enhanced_for_statement" if is_name("name") => {
                    is_local = true;
                    self.add(class("type").unwrap_or_default(), None);
                }
                "instanceof_expression" if is_name("name") || is_name("left") => {
                    is_local |= is_name("name");
                    self.add(class("right").unwrap_or_default(), None);
                }
                "variable_declarator" if is_name("name") => {
                    is_local = true;
                    let class = node.parent().and_then(|p| p.child_by_field_name("type"));
                    self.assigned(class, node.child_by_field_name("value"));
                }
                "assignment_expression" if is_name("left") => {
                    self.assigned(None, node.child_by_field_name("right"));
                }
                _ => {}
            }
        }
        if !is_local {
            for class in self.declared.variable_types(name, None) {
                self.add(class, None);
            }
        }
    }

    /// A variable of the type `class` gets `value`.
    fn assigned(&mut self, class: Option<Node<'t>>, value: Option<Node<'t>>) {
        let class = class.map_or(ANY, |c| self.text(c));
        let is_new = |v: &Node| v.kind() == "object_creation_expression";
        if !value.as_ref().is_some_and(is_new) {
            self.add(class, None);
        }
        if let Some(value) = value.filter(|v| is_new(v) || CARRIERS.contains(&class)) {
            self.read(value);
        }
    }

    /// `parameter`: the index, if `class` is the type of a parameter of the function.
    fn add(&mut self, class: &str, parameter: Option<usize>) {
        let class = self.bound(class);
        let hash = || get_hashed_node_value(self.function, self.code);
        self.sent.push(SentObject {
            parameter: parameter
                .filter(|_| CARRIERS.contains(&class.as_str()))
                .map(|at| (hash(), at)),
            class,
            reads_class: self.text(self.function).contains("getClass()"),
        });
    }

    /// `T` -> `X`, if a type parameter `T extends X` is in scope.
    fn bound(&self, class: &str) -> String {
        let around = std::iter::successors(Some(self.function), |n| n.parent());
        let parameters = around
            .filter_map(|n| n.child_by_field_name("type_parameters"))
            .flat_map(named_children);
        for parameter in parameters {
            let parts = named_children(parameter);
            let Some(name) = parts.iter().find(|p| p.kind() == "type_identifier") else {
                continue;
            };
            if self.text(*name) == class {
                let bound = parts.iter().find(|p| p.kind() == "type_bound");
                let bound = bound.and_then(|b| named_children(*b).first().copied());
                return bound.map_or(ANY, |b| self.text(b)).to_string();
            }
        }
        class.to_string()
    }
}
