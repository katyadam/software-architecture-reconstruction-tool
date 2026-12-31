//! The type declaring an annotated method.

use models::ir::syntax::DeclaredTypes;
use statix::{java::client_bases::client_base, util::node_text_without_comments};
use tree_sitter::Node;

use crate::extraction::{
    endpoints::annotations::{get_annotations_from_modifiers, is_named},
    restcalls::identification::declared_clients::mapped_interfaces::mapped_interface,
};

pub(crate) const TYPE_KINDS: &[&str] = &[
    "class_declaration",
    "interface_declaration",
    "enum_declaration",
    "record_declaration",
    "annotation_type_declaration",
];

/// Package, types, constants (fields with a value), mapped interfaces and mentioned type names of a file.
pub fn declared_types(root: Node, code: &str) -> DeclaredTypes {
    let mut types = DeclaredTypes::default();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "package_declaration" => {
                let name = node
                    .named_children(&mut node.walk())
                    .find(|c| matches!(c.kind(), "scoped_identifier" | "identifier"));
                types.package = name.map_or("", |n| &code[n.byte_range()]).to_string();
            }
            // An interface declares constants, every other type fields.
            "field_declaration" | "constant_declaration" => {
                if let Some(owner) = enclosing_type(node) {
                    let constants = types.constants.entry(type_path(owner, code)).or_default();
                    constants.extend(constants_of(node, code));
                }
            }
            kind if TYPE_KINDS.contains(&kind) => {
                let path = type_path(node, code);
                types.constants.entry(path.clone()).or_default();
                if kind == "interface_declaration" {
                    let interface = mapped_interface(node, code);
                    types.mapped_interfaces.insert(path.clone(), interface);
                }
                types.supertypes.insert(path, supertypes_of(node, code));
            }
            // Written with its package.
            "scoped_type_identifier" => {
                types.mentioned.insert(code[node.byte_range()].to_string());
            }
            // By naming convention; `Type.call()` and `@Type` hold plain identifiers.
            "type_identifier" | "identifier"
                if code[node.byte_range()].starts_with(|c: char| c.is_uppercase()) =>
            {
                types.mentioned.insert(code[node.byte_range()].to_string());
            }
            _ => {}
        }
        stack.extend(node.named_children(&mut node.walk()));
    }
    types
}

/// Types a declaration extends or implements, as written, without type arguments.
fn supertypes_of(declaration: Node, code: &str) -> Vec<String> {
    let mut stack: Vec<Node> = declaration
        .named_children(&mut declaration.walk())
        .filter(|c| {
            matches!(
                c.kind(),
                "superclass" | "super_interfaces" | "extends_interfaces"
            )
        })
        .collect();
    let mut names = Vec::new();
    while let Some(node) = stack.pop() {
        match node.kind() {
            "type_identifier" | "scoped_type_identifier" => {
                names.push(code[node.byte_range()].to_string());
            }
            "type_arguments" => {}
            _ => stack.extend(node.named_children(&mut node.walk())),
        }
    }
    names
}

/// Name and value of each constant a field declaration gives a value; for a client its base url.
fn constants_of(field: Node, code: &str) -> Vec<(String, String)> {
    field
        .children_by_field_name("declarator", &mut field.walk())
        .filter_map(|d| {
            let part = |field| d.child_by_field_name(field);
            let text = |field| part(field).map(|n| node_text_without_comments(n, code));
            let base = part("value").and_then(|value| client_base(value, code));
            let base = base.map(|n| node_text_without_comments(n, code));
            Some((text("name")?, base.or_else(|| text("value"))?))
        })
        .collect()
}

pub struct DeclaringType<'a> {
    kind: &'a str,
    /// Dotted path from the file's top level: `Outer.Inner`.
    pub path: String,
    pub annotations: Vec<String>,
}

impl DeclaringType<'_> {
    pub fn is_feign_client(&self) -> bool {
        self.kind == "interface_declaration"
            && self.annotations.iter().any(|a| is_named(a, "@FeignClient"))
    }
}

/// Nearest type declaration enclosing `node`; `None` inside an anonymous class, whose
/// methods get no prefix from the outer type.
pub fn declaring_type<'a>(node: Node<'a>, code: &str) -> Option<DeclaringType<'a>> {
    let owner = enclosing_type(node)?;
    let modifiers = owner
        .children(&mut owner.walk())
        .find(|c| c.kind() == "modifiers");
    Some(DeclaringType {
        kind: owner.kind(),
        path: type_path(owner, code),
        annotations: modifiers
            .map(|m| get_annotations_from_modifiers(m, code))
            .unwrap_or_default(),
    })
}

pub(crate) fn enclosing_type(node: Node) -> Option<Node> {
    let mut curr = node.parent();
    while let Some(n) = curr {
        if n.kind() == "class_body"
            && n.parent().map(|p| p.kind()) == Some("object_creation_expression")
        {
            return None;
        }
        if TYPE_KINDS.contains(&n.kind()) {
            return Some(n);
        }
        curr = n.parent();
    }
    None
}

/// Dotted path of the type declaration `node`.
pub(crate) fn type_path(node: Node, code: &str) -> String {
    let mut names = Vec::new();
    let mut curr = Some(node);
    while let Some(n) = curr {
        if TYPE_KINDS.contains(&n.kind())
            && let Some(name) = n.child_by_field_name("name")
        {
            names.push(&code[name.byte_range()]);
        }
        curr = n.parent();
    }
    names.reverse();
    names.join(".")
}
