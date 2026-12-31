//! Fields whose value is not the one they are declared with, and names that hide a field.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use models::ir::syntax::DeclaredTypes;
use tree_sitter::Node;

use crate::extraction::{
    enclosing_lookup::get_hashed_node_value,
    endpoints::{
        annotations::{get_annotations_from_modifiers, is_named},
        declaring_type::{TYPE_KINDS, enclosing_type, type_path},
    },
    generated_constructors,
    initializers::{initializer_around, initializer_hash, is_initializer},
    objects::client_beans,
    spring_values::{method_around, type_of_parameter},
};

/// Annotations that leave a field alone. Any other can inject a value (`@Value`, `@Autowired`,
/// `@NacosValue`) or generate code that sets it (`@Setter`).
pub(super) const HARMLESS: &[&str] = &[
    "@Deprecated",
    "@Getter",
    "@NonNull",
    "@Nonnull",
    "@NotBlank",
    "@NotEmpty",
    "@NotNull",
    "@Nullable",
    "@SuppressWarnings",
    "@VisibleForTesting",
];

/// Annotations of a class that set its fields: property binding, and the setters, constructors
/// and builders Lombok generates. They leave out final fields with a value, and static ones.
// ponytail: a generated setter counts as called; look for its calls if real projects need it.
const SETTERS: &[&str] = &[
    "@ConfigurationProperties",
    "@Setter",
    "@Data",
    "@Builder",
    "@SuperBuilder",
];

const ALL_ARGUMENTS: &str = "@AllArgsConstructor";

/// Parts of a type that hold local variables or the fields of an anonymous class.
const MEMBERS: &[&str] = &[
    "field_declaration",
    "constant_declaration",
    "static_initializer",
    "method_declaration",
    "constructor_declaration",
    "compact_constructor_declaration",
    "block",
    "lambda_expression",
    "object_creation_expression",
    "enum_constant",
];

/// Names bound inside a member, by the id of its node.
type BoundNames = HashMap<usize, BTreeSet<String>>;

/// Records the fields that can change and the names that hide a field in a method.
pub fn record_changes(root: Node, code: &str, types: &mut DeclaredTypes) {
    let nodes = descendants(root);
    let mut declared = BTreeMap::new();
    for field in nodes.iter().filter(|n| n.kind() == "field_declaration") {
        for (path, is_final) in record_field(*field, code, types) {
            // Local classes of two methods can have one path; the wider field counts.
            if declared.contains_key(&path) {
                types.uninherited.remove(&path);
            }
            declared.insert(path, is_final);
        }
    }
    for component in nodes.iter().filter(|n| is_record_component(**n)) {
        let name = field_text(*component, "name", code);
        let path = format!("{}.{name}", type_path(*component, code));
        types.assigned.insert(path);
    }
    generated_constructors::record(&nodes, code, types);
    client_beans::record(&nodes, code, types);
    let bound = bound_names(&nodes, code);
    for target in nodes.iter().filter_map(|n| assigned_target(*n)) {
        record_assignment(target, code, &declared, &bound, types);
    }
    for named in nodes.iter().filter(|n| TYPE_KINDS.contains(&n.kind())) {
        record_anonymous(*named, type_path(*named, code), code, types);
    }
    for method in nodes
        .iter()
        .filter(|n| matches!(n.kind(), "method_declaration" | "constructor_declaration"))
    {
        let hash = get_hashed_node_value(*method, code);
        record_anonymous(*method, hash.clone(), code, types);
        if let Some(names) = outermost_member(*method).and_then(|m| bound.get(&m.id())) {
            types.bound.entry(hash).or_default().extend(names.clone());
        }
    }
    for body in nodes.iter().filter(|n| n.kind() == "class_body") {
        let around = initializer_around(*body).filter(|_| method_around(*body).is_none());
        // Its calls can stand in the anonymous class.
        if let Some((around, member)) = around.zip(body.named_child(0)) {
            record_anonymous(member, initializer_hash(around, code), code, types);
        }
    }
    for part in nodes.iter().filter(|n| is_initializer(**n)) {
        if let Some(names) = outermost_member(*part).and_then(|m| bound.get(&m.id())) {
            let hash = initializer_hash(*part, code);
            types.bound.insert(hash, names.clone());
        }
    }
}

/// Paths (`Outer.field`) of the fields declared by `field`, with whether they are final.
fn record_field(field: Node, code: &str, types: &mut DeclaredTypes) -> Vec<(String, bool)> {
    let Some(owner) = enclosing_type(field) else {
        return Vec::new();
    };
    let is_final = has_modifier(field, "final");
    // The compiler puts the value of a final field where the field is read.
    let has_setter = |names: &[&str]| {
        !has_modifier(field, "static")
            && has_annotation(owner, code, |a| names.iter().any(|s| is_named(a, s)))
    };
    let is_reset = !is_final
        && (has_annotation(field, code, |a| !HARMLESS.iter().any(|h| is_named(a, h)))
            || has_setter(SETTERS));
    let is_set = is_reset || !is_final && has_setter(&[ALL_ARGUMENTS]);
    let mut declared = Vec::new();
    for declarator in field.children_by_field_name("declarator", &mut field.walk()) {
        let name = field_text(declarator, "name", code);
        let path = format!("{}.{name}", type_path(owner, code));
        if is_set || declarator.child_by_field_name("value").is_none() {
            types.assigned.insert(path.clone());
        }
        if is_reset {
            types.reset.insert(path.clone());
        }
        let is_private = has_modifier(field, "private");
        if !is_private && !is_final {
            types.exposed.insert(path.clone());
        }
        if !has_modifier(field, "public") && !has_modifier(field, "protected") {
            types.uninherited.insert(path.clone(), is_private);
        }
        declared.push((path, is_final));
    }
    declared
}

/// `String base` of `record Client(String base)`: a field without a known value.
pub(super) fn is_record_component(node: Node) -> bool {
    let list = node.parent().filter(|_| node.kind() == "formal_parameter");
    list.and_then(|l| l.parent())
        .is_some_and(|p| p.kind() == "record_declaration")
}

/// Marks the field that the assignment to `target` changes, or each it may change.
fn record_assignment(
    target: Node,
    code: &str,
    declared: &BTreeMap<String, bool>,
    bound: &BoundNames,
    types: &mut DeclaredTypes,
) {
    let (object, name) = match target.kind() {
        "identifier" => ("", &code[target.byte_range()]),
        "field_access" => (
            field_text(target, "object", code),
            field_text(target, "field", code),
        ),
        _ => return,
    };
    let own = format!("{}.{name}", type_path(target, code));
    let field = declared.get(&own).filter(|_| matches!(object, "" | "this"));
    let is_bound = object.is_empty()
        && outermost_member(target)
            .and_then(|m| bound.get(&m.id()))
            .is_some_and(|names| names.contains(name));
    // An anonymous class can inherit another field of the name.
    if let (Some(is_final), Some(_)) = (field, enclosing_type(target)) {
        // A local variable of the name counts as the field.
        if !is_final {
            let method = method_around(target).filter(|_| object.is_empty());
            let parameter = method.and_then(|m| type_of_parameter(name, m, code));
            if parameter.is_none() && !is_in_constructor(target) {
                types.reset.insert(own.clone());
            }
            types.assigned.insert(own);
        }
        return;
    }
    if !(is_bound && field.is_none()) {
        // The field of an outer class, a superclass or any other object.
        let nested = format!(".{name}");
        let same_name = declared
            .iter()
            .filter(|(path, is_final)| !**is_final && path.ends_with(&nested));
        let same_name: Vec<_> = same_name.map(|(path, _)| path.clone()).collect();
        types.reset.extend(same_name.iter().cloned());
        types.assigned.extend(same_name);
        types.assigned.insert(name.to_string());
    }
}

/// Does `node` run in a constructor, and not later in a lambda or an inner class?
fn is_in_constructor(node: Node) -> bool {
    let around = std::iter::successors(node.parent(), |n| n.parent());
    let mut around = around.filter(|n| MEMBERS.contains(&n.kind()) && n.kind() != "block");
    around
        .next()
        .is_some_and(|n| n.kind() == "constructor_declaration")
}

/// `x` of `x = ..`, `x += ..` and `x++`.
pub(super) fn assigned_target(node: Node) -> Option<Node> {
    match node.kind() {
        "assignment_expression" => node.child_by_field_name("left"),
        "update_expression" => node.named_child(0),
        _ => None,
    }
}

fn bound_names(nodes: &[Node], code: &str) -> BoundNames {
    let mut bound = BoundNames::new();
    for node in nodes {
        let Some(name) = bound_name(*node) else {
            continue;
        };
        if let Some(member) = outermost_member(*node) {
            let is_field =
                |p: &Node| matches!(p.kind(), "field_declaration" | "constant_declaration");
            let field = node.parent().filter(is_field);
            // Fields of a named class are found by its path.
            if field.is_some_and(|f| enclosing_type(f).is_some()) {
                continue;
            }
            let names = bound.entry(member.id()).or_default();
            let name = &code[name.byte_range()];
            if field.is_some() {
                names.insert(format!("this.{name}"));
            }
            names.insert(name.to_string());
        }
    }
    bound
}

/// Name of the variable that `node` declares.
pub(super) fn bound_name(node: Node) -> Option<Node> {
    match node.kind() {
        "variable_declarator"
        | "formal_parameter"
        | "catch_formal_parameter"
        | "enhanced_for_statement"
        | "resource"
        | "instanceof_expression" => node.child_by_field_name("name"),
        // `x -> ..`, `(x, y) -> ..` and patterns.
        "identifier" => node
            .parent()
            .filter(|p| match p.kind() {
                "lambda_expression" => p.child_by_field_name("parameters") == Some(node),
                kind => matches!(
                    kind,
                    "inferred_parameters" | "type_pattern" | "record_pattern_component"
                ),
            })
            .map(|_| node),
        _ => None,
    }
}

fn outermost_member(node: Node) -> Option<Node> {
    std::iter::successors(Some(node), |n| n.parent())
        .filter(|n| MEMBERS.contains(&n.kind()))
        .last()
}

/// Records `Job` of each `new Job<X>() { .. }` between `node` and the next named type under `key`.
fn record_anonymous(node: Node, key: String, code: &str, types: &mut DeclaredTypes) {
    let around: Vec<String> = std::iter::successors(node.parent(), |n| n.parent())
        .take_while(|n| !TYPE_KINDS.contains(&n.kind()))
        .filter(|n| n.kind() == "class_body")
        .filter_map(|body| body.parent())
        .filter(|n| n.kind() == "object_creation_expression")
        .filter_map(|n| field_text(n, "type", code).split('<').next())
        .map(|name| name.trim().to_string())
        .collect();
    if !around.is_empty() {
        types.anonymous.entry(key).or_default().extend(around);
    }
}

pub(super) fn descendants(root: Node) -> Vec<Node> {
    let mut nodes = vec![root];
    let mut next = 0;
    while let Some(node) = nodes.get(next).copied() {
        nodes.extend(node.named_children(&mut node.walk()));
        next += 1;
    }
    nodes
}

pub(super) fn modifiers(declaration: Node) -> Option<Node> {
    declaration
        .children(&mut declaration.walk())
        .find(|c| c.kind() == "modifiers")
}

pub(super) fn has_modifier(declaration: Node, modifier: &str) -> bool {
    modifiers(declaration).is_some_and(|m| m.children(&mut m.walk()).any(|c| c.kind() == modifier))
}

pub(super) fn has_annotation(
    declaration: Node,
    code: &str,
    is_wanted: impl Fn(&str) -> bool,
) -> bool {
    let written = modifiers(declaration).map(|m| get_annotations_from_modifiers(m, code));
    written.unwrap_or_default().iter().any(|a| is_wanted(a))
}

pub(super) fn field_text<'c>(node: Node, field: &str, code: &'c str) -> &'c str {
    node.child_by_field_name(field)
        .map_or("", |n| &code[n.byte_range()])
}
