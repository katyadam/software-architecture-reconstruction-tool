//! Spring `@Value("${key}")` fields and parameters, which have the value of the setting.

use std::collections::{BTreeMap, BTreeSet};

use models::{
    DestinationField, MessageEdge,
    interaction_kind::{is_reflexive, limiting_host, port_of},
    ir::{
        ast::{Expr, Stmt},
        project::Sited,
        syntax::{DeclaredTypes, FileRecord, Setting},
    },
    placeholders::{OPEN, Properties, PropertyScopes, expand_known, names_secret},
};
use statix::{
    java::client_bases::client_base,
    strings::{split_concat, unquote},
};
use tree_sitter::Node;

use crate::extraction::{
    enclosing_lookup::get_hashed_node_value,
    endpoints::{
        annotations::{get_annotations_from_modifiers, is_named, is_string_literal, path_values},
        declaring_type::{enclosing_type, type_path},
    },
    fields::{assigned_target, descendants, field_text, is_record_component, modifiers},
    properties::server_port,
};

const VALUE: &str = "@Value";
/// Start of a Spring expression, which is not evaluated.
const EXPRESSION: &str = "#{";
pub(super) const METHODS: &[&str] = &["method_declaration", "constructor_declaration"];
/// Other types convert the text, or decide on a branch.
const PLAIN_TYPES: &[&str] = &["String", "int", "long", "Integer", "Long"];

/// Records the settings of the fields and parameters of a file.
pub fn record(root: Node, code: &str, types: &mut DeclaredTypes) {
    // With or without its package.
    if ![VALUE, "annotation.Value"].iter().any(|v| code.contains(v)) {
        return;
    }
    let nodes = descendants(root);
    let mut fields = BTreeSet::new();
    for node in &nodes {
        let setting = setting_of(*node, code);
        if let Some(setting) = setting.clone().filter(|_| is_record_component(*node)) {
            let settings = types.settings.entry(type_path(*node, code)).or_default();
            settings.insert(field_text(*node, "name", code).to_string(), setting);
        } else if let Some(owner) = (node.kind() == "field_declaration")
            .then(|| enclosing_type(*node))
            .flatten()
        {
            let path = type_path(owner, code);
            for declarator in node.children_by_field_name("declarator", &mut node.walk()) {
                let name = field_text(declarator, "name", code).to_string();
                fields.insert(format!("{path}.{name}"));
                if let Some(setting) = setting.clone() {
                    let settings = types.settings.entry(path.clone()).or_default();
                    settings.insert(name, setting);
                }
            }
        } else if let (Some(setting), Some(method)) = (setting, method_of(*node)) {
            let name = field_text(*node, "name", code);
            for method in readers_of(name, method, code) {
                let hash = get_hashed_node_value(method, code);
                let settings = types.settings.entry(hash).or_default();
                settings.insert(name.to_string(), setting.clone());
            }
        }
    }
    if !types.settings.is_empty() {
        record_assigned(&nodes, code, &fields, types);
    }
}

/// The setting of a field or parameter with `@Value`.
fn setting_of(declaration: Node, code: &str) -> Option<Setting> {
    if !matches!(declaration.kind(), "field_declaration" | "formal_parameter") {
        return None;
    }
    let annotations = get_annotations_from_modifiers(modifiers(declaration)?, code);
    let value = annotations.iter().find(|a| is_named(a, VALUE))?;
    let text = path_values(value).into_iter().next()?;
    let text = unquote(text).filter(|_| is_string_literal(text))?.trim();
    // `${key:#{null}}`: no default.
    let text = match text.split_once(":#{") {
        Some((key, _)) if key.starts_with(OPEN) && !key.contains('}') && text.ends_with("}}") => {
            format!("{key}}}")
        }
        _ => text.to_string(),
    };
    (text.contains(OPEN) && !text.contains(EXPRESSION)).then(|| Setting {
        is_fixed: PLAIN_TYPES.contains(&field_text(declaration, "type", code)),
        text,
    })
}

/// `method` and the methods of its anonymous classes that can read its parameter `name`.
fn readers_of<'a>(name: &str, method: Node<'a>, code: &str) -> Vec<Node<'a>> {
    let mut methods = descendants(method);
    methods.retain(|inner| {
        METHODS.contains(&inner.kind())
            && (*inner == method || type_of_parameter(name, *inner, code).is_none())
    });
    methods
}

pub(super) fn type_of_parameter<'a>(name: &str, method: Node, code: &'a str) -> Option<&'a str> {
    let parameters = method.child_by_field_name("parameters")?;
    let mut cursor = parameters.walk();
    let mut parameters = parameters.named_children(&mut cursor);
    let parameter = parameters.find(|p| field_text(*p, "name", code) == name)?;
    Some(field_text(parameter, "type", code))
}

fn method_of(parameter: Node) -> Option<Node> {
    let method = parameter.parent()?.parent()?;
    METHODS.contains(&method.kind()).then_some(method)
}

/// Records the fields that a constructor or setter fills from its settings, and those that have
/// another value too. `fields`: the paths of all fields.
fn record_assigned(
    nodes: &[Node],
    code: &str,
    fields: &BTreeSet<String>,
    types: &mut DeclaredTypes,
) {
    let mut assigned: BTreeMap<&str, Vec<(Node, String)>> = BTreeMap::new();
    for target in nodes.iter().filter_map(|n| assigned_target(*n)) {
        let name = code[target.byte_range()].rsplit('.').next();
        let name = name.unwrap_or_default().trim();
        let own = format!("{}.{name}", type_path(target, code));
        assigned.entry(name).or_default().push((target, own));
    }
    for path in fields {
        let (class, name) = path.rsplit_once('.').unwrap_or(("", path));
        let targets = assigned.get(name).into_iter().flatten();
        // A type with a field of that name assigns its own, and a method its local variable.
        let mut targets = targets.filter(|(target, own)| {
            (own == path || !fields.contains(own)) && !is_local(*target, code, types)
        });
        let (first, more) = (targets.next(), targets.next());
        let known = types.settings.get_mut(class).and_then(|s| s.get_mut(name));
        match (known, first, more) {
            (Some(setting), Some(_), _) => setting.is_fixed = false,
            (None, Some((target, own)), None) if own == path => {
                let is_changed = |parameter: &str| {
                    let targets = assigned.get(parameter).into_iter().flatten();
                    targets.into_iter().any(|(t, _)| {
                        t.kind() == "identifier" && method_around(*t) == method_around(*target)
                    })
                };
                if let Some(setting) = assigned_setting(*target, code, types, &is_changed) {
                    let settings = types.settings.entry(class.to_string()).or_default();
                    settings.insert(name.to_string(), setting);
                }
            }
            _ => {}
        }
    }
}

pub(super) fn method_around(node: Node) -> Option<Node> {
    std::iter::successors(node.parent(), Node::parent).find(|n| METHODS.contains(&n.kind()))
}

/// Is `target` a name that its method binds?
fn is_local(target: Node, code: &str, types: &DeclaredTypes) -> bool {
    let method = method_around(target).filter(|_| target.kind() == "identifier");
    let bound = method.and_then(|m| types.bound.get(&get_hashed_node_value(m, code)));
    bound.is_some_and(|names| names.contains(&code[target.byte_range()]))
}

/// The setting that is `value` in `this.field = value;`, a concatenation of settings and literals that
/// always runs.
fn assigned_setting(
    target: Node,
    code: &str,
    types: &DeclaredTypes,
    is_changed: &dyn Fn(&str) -> bool,
) -> Option<Setting> {
    let assignment = target.parent()?;
    let method = assignment.parent()?.parent()?.parent()?;
    let is_plain = field_text(assignment, "operator", code) == "=";
    let written = &code[target.byte_range()];
    let is_own = !written.contains('.') || written.starts_with("this.");
    if !is_plain || !is_own || !METHODS.contains(&method.kind()) {
        return None;
    }
    let hash = get_hashed_node_value(method, code);
    let parameters = types.settings.get(&hash)?;
    let text_of = |operand: &str| match unquote(operand) {
        Some(literal) => Some(literal.to_string()),
        None => {
            let setting = parameters.get(operand).filter(|s| s.is_fixed)?;
            (!is_changed(operand)).then(|| setting.text.clone())
        }
    };
    let right = assignment.child_by_field_name("right")?;
    let right = client_base(right, code).unwrap_or(right);
    let operands = split_concat(&code[right.byte_range()]);
    // Of any type, like a list of topics.
    if let [name] = operands[..] {
        return parameters.get(name).filter(|_| !is_changed(name)).cloned();
    }
    // Two numbers are added.
    let is_text = |operand: &&str| {
        unquote(operand).is_some() || type_of_parameter(operand, method, code) == Some("String")
    };
    if !operands.iter().take(2).any(is_text) {
        return None;
    }
    let text: String = operands
        .into_iter()
        .map(text_of)
        .collect::<Option<String>>()?;
    let is_fixed = true;
    text.contains(OPEN).then_some(Setting { text, is_fixed })
}

/// Names the setting itself in each destination of `edges` that is just a variable with one: also
/// without a value it then is no name.
pub fn name_settings(
    mut edges: Vec<Sited<MessageEdge>>,
    types: &DeclaredTypes,
) -> Vec<Sited<MessageEdge>> {
    if types.settings.is_empty() {
        return edges;
    }
    for edge in &mut edges {
        for field in DestinationField::ALL {
            let Some(raw) = edge.field(field).map(str::to_string) else {
                continue;
            };
            let Some(setting) = named_by(&raw, &edge.function_hash, types) else {
                continue;
            };
            let is_whole = setting.starts_with(OPEN) && setting.ends_with('}');
            let source = match is_whole {
                true => setting.to_string(),
                false => format!("\"{setting}\""),
            };
            if edge.destination == raw {
                edge.destination = source.clone();
            }
            *edge.field_mut(field) = Some(source);
        }
    }
    edges
}

/// The text of the setting that `name` reads in the method with this hash.
fn named_by<'a>(name: &str, method: &str, types: &'a DeclaredTypes) -> Option<&'a str> {
    let bound = types.bound.get(method);
    if bound.is_some_and(|names| names.contains(name)) {
        let parameter = types.settings.get(method)?.get(name)?;
        return Some(&parameter.text);
    }
    let field = name.strip_prefix("this.").unwrap_or(name);
    let with_value = types.constants.iter().filter(|(class, constants)| {
        let is_setting = |s: &BTreeMap<_, _>| s.contains_key(field);
        constants.contains_key(field) && !types.settings.get(*class).is_some_and(is_setting)
    });
    let classes = types.settings.iter();
    // An edge without a method can also read a parameter.
    let classes =
        classes.filter(|(scope, _)| method.is_empty() || types.constants.contains_key(*scope));
    let mut texts = classes.filter_map(|(_, settings)| Some(&settings.get(field)?.text));
    let text = texts.next()?;
    (texts.all(|other| other == text) && with_value.count() == 0).then_some(text)
}

/// Gives the fields and parameters of `records` the values that their settings have in the module
/// of the file. One without a known value stays a name.
pub fn bind(records: &mut [FileRecord], scopes: &PropertyScopes) {
    for record in records {
        let types = &mut record.declared_types;
        let settings = std::mem::take(&mut types.settings).into_iter();
        for (scope, settings) in settings {
            for (name, setting) in settings.into_iter().filter(|(_, s)| s.is_fixed) {
                let properties = scopes.scope(&record.file_path);
                let text = expand_known(&setting.text, properties);
                let is_local = is_local_service(&text, properties, scopes);
                let Some(value) =
                    Some(text).filter(|v| tells_service(v, &record.file_path, is_local))
                else {
                    continue;
                };
                if let Some(constants) = types.constants.get_mut(&scope) {
                    types.assigned.remove(&format!("{scope}.{name}"));
                    constants.insert(name, format!("\"{value}\""));
                    continue;
                }
                let methods = record.callables.iter_mut();
                for method in methods.filter(|m| m.metadata.hash == scope) {
                    let declaration = Stmt::Declaration {
                        name: name.clone(),
                        dtype: Some("String".to_string()),
                        value: Expr::Literal(value.clone()),
                    };
                    method.ast.statements.insert(0, declaration);
                }
            }
        }
    }
}

/// `http://localhost:81` if the port tells a service, other than the one that reads `properties`.
fn is_local_service(value: &str, properties: Option<&Properties>, scopes: &PropertyScopes) -> bool {
    let Some(port) = port_of(value) else {
        return false;
    };
    let is_own = properties.and_then(server_port).as_deref() == Some(port);
    !is_own && scopes.local_ports.contains(port) && is_reflexive(value, &[], &[])
}

/// Can `text`, the value of a field or parameter `name`, be the one of a URL or destination?
pub(super) fn is_usable(name: &str, text: &str, file: &str) -> bool {
    !names_secret(name) && tells_service(text, file, false)
}

/// Not for a loopback or public host, unless it `is_local_service`: it says where a local run or
/// the world finds a service, so only the path tells which one it is.
fn tells_service(value: &str, file: &str, is_local: bool) -> bool {
    let url = match value.contains("://") {
        true => value.to_string(),
        false => format!("http://{value}"),
    };
    let is_source =
        value.contains(['"', '\\', '\n']) || value.contains(OPEN) || value.contains(EXPRESSION);
    // Without port or path it can be a topic: `shop.orders.eu`.
    let is_bare = !value.contains([':', '/']);
    let is_elsewhere = !is_local && is_reflexive(&url, &[], &[])
        || !is_bare && limiting_host(&url, file, &[]).is_some();
    // What is left of a password with a `/`: `http://user:pa/ss@host`.
    let authority = value.rsplit("://").next().and_then(|a| a.split('/').next());
    let port = authority.and_then(|a| a.rsplit_once(':'));
    let has_secret = value.contains('@') && port.is_some_and(|(_, p)| p.parse::<u16>().is_err());
    !is_source && !is_elsewhere && !has_secret
}
