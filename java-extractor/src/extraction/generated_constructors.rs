//! The constructors of records and those that Lombok adds, which only set fields, and the classes
//! whose constructor the framework calls.

use models::ir::syntax::DeclaredTypes;
use tree_sitter::Node;

use crate::extraction::{
    endpoints::{annotations::is_named, declaring_type::type_path},
    fields::{field_text, has_annotation, has_modifier, is_record_component},
};

const ALL_FIELDS: &[&str] = &["@AllArgsConstructor", "@Value"];
const REQUIRED_FIELDS: &[&str] = &["@RequiredArgsConstructor", "@Data", "@Value"];

const MANAGED: &[&str] = &[
    "@Component",
    "@Service",
    "@Repository",
    "@Controller",
    "@RestController",
    "@ControllerAdvice",
    "@RestControllerAdvice",
    "@SpringBootApplication",
    "@ApplicationScoped",
    "@RequestScoped",
    "@Stateless",
    "@Configuration",
    "@Named",
    "@Singleton",
];

/// Records the fields that each generated constructor sets, in the order of its parameters.
pub fn record(nodes: &[Node], code: &str, types: &mut DeclaredTypes) {
    for node in nodes {
        let found = match node.kind() {
            "record_declaration" => of_record(*node, code),
            "class_declaration" => of_class(*node, code),
            _ => continue,
        };
        let is_abstract = has_modifier(*node, "abstract");
        if !is_abstract && has_annotation(*node, code, |a| MANAGED.iter().any(|m| is_named(a, m))) {
            types.managed.insert(type_path(*node, code));
        }
        if !found.is_empty() {
            let path = type_path(*node, code);
            types.generated_constructors.insert(path, found);
        }
    }
}

fn of_record(record: Node, code: &str) -> Vec<Vec<String>> {
    // A compact constructor can change the values.
    let is_compact = |n: Node| n.kind() == "compact_constructor_declaration";
    if members(record).into_iter().any(is_compact) {
        return vec![];
    }
    let list = record.child_by_field_name("parameters");
    let components = list.map(|l| l.named_children(&mut l.walk()).collect::<Vec<_>>());
    let components = components.unwrap_or_default().into_iter();
    let names = components.filter(|c| is_record_component(*c));
    vec![names.map(|c| field_text(c, "name", code).into()).collect()]
}

fn of_class(class: Node, code: &str) -> Vec<Vec<String>> {
    let has =
        |wanted: &[&str]| has_annotation(class, code, |a| wanted.iter().any(|w| is_named(a, w)));
    let (mut all, mut required) = (vec![], vec![]);
    for field in members(class) {
        if field.kind() != "field_declaration" || has_modifier(field, "static") {
            continue;
        }
        let is_final = has_modifier(field, "final") || has(&["@Value"]);
        let is_needed = is_final || has_annotation(field, code, |a| is_named(a, "@NonNull"));
        for declarator in field.children_by_field_name("declarator", &mut field.walk()) {
            let name = field_text(declarator, "name", code).to_string();
            let has_value = declarator.child_by_field_name("value").is_some();
            if !(is_final && has_value) {
                all.push(name.clone());
            }
            if is_needed && !has_value {
                required.push(name);
            }
        }
    }
    let all = has(ALL_FIELDS).then_some(all);
    let none = has(&["@NoArgsConstructor"]).then(Vec::new);
    let required = has(REQUIRED_FIELDS).then_some(required);
    all.into_iter().chain(required).chain(none).collect()
}

fn members(class: Node) -> Vec<Node> {
    let body = class.child_by_field_name("body");
    body.map_or(vec![], |b| b.named_children(&mut b.walk()).collect())
}
