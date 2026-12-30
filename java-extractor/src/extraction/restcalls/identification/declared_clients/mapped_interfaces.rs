//! What the interfaces of a file say about the requests of Feign and MicroProfile clients.

use models::{
    Endpoint, RestCall,
    ir::syntax::{MappedInterface, MappedMethod},
    source_code::SourceSpan,
};
use statix::strings::{join_url, normalize_whitespace};
use tree_sitter::Node;

use super::microprofile::registered;
use crate::extraction::{
    enclosing_lookup::get_hashed_node_value,
    endpoints::annotations::{
        annotation_args, are_annotations_specifying_endpoint, expand_annotations,
        first_string_literal, get_annotations_from_modifiers, is_named, is_subresource_locator,
        named_arg, path_values,
    },
};

/// What the interface `node` gives a client: its own mappings, or those of a parent.
pub(crate) fn mapped_interface(node: Node, code: &str) -> MappedInterface {
    let annotations = annotations_of(node, code);
    let methods = children_of(node, "body").into_iter();
    let mut clauses = children(node).into_iter();
    let clause = clauses.find(|c| c.kind() == "extends_interfaces");
    let (config_key, base_uri) = registered(&annotations).unzip();
    let feign_host = feign_host(&annotations).map(|host| format!("\"{host}\""));
    MappedInterface {
        host: feign_host.or(base_uri.flatten()),
        config_key,
        prefix: interface_prefix(&annotations),
        methods: methods
            .filter(|n| n.kind() == "method_declaration")
            .filter_map(|method| mapped_method(method, node, code))
            .collect(),
        extends: clause.map_or(String::new(), |c| code[c.byte_range()].to_string()),
        span: span_of(node),
    }
}

/// One request per (verb, path) of the method's mapping, read by the endpoint parser. A method with
/// a body and no mapping has none, but can replace one that has.
fn mapped_method(method: Node, interface: Node, code: &str) -> Option<MappedMethod> {
    let annotations = annotations_of(method, code);
    let is_mapped =
        are_annotations_specifying_endpoint(&annotations) && !is_subresource_locator(&annotations);
    if !is_mapped && method.child_by_field_name("body").is_none() {
        return None;
    }
    let text = |field| {
        let node = method.child_by_field_name(field);
        node.map_or("", |n| &code[n.byte_range()])
    };
    let (name, parameters) = (text("name"), normalize_whitespace(text("parameters")));
    let request = RestCall {
        function_name: format!("{} {name}{parameters}", text("type")),
        function_hash: get_hashed_node_value(method, code),
        source_span: span_of(method),
        ..Default::default()
    };
    let mappings = expand_annotations(Endpoint::default(), &annotations).into_iter();
    Some(MappedMethod {
        signature: signature(name, method, interface, code),
        requests: mappings
            .filter(|_| is_mapped)
            .map(|mapping| RestCall {
                http_method: mapping.http_method,
                target_uri: mapping.uri_expr.unwrap_or(format!("\"{}\"", mapping.uri)),
                ..request.clone()
            })
            .collect(),
    })
}

/// The name and the types of the parameters, where a type variable has an empty name.
fn signature(name: &str, method: Node, interface: Node, code: &str) -> Vec<String> {
    // `T extends Item` -> `T`
    let first_word = |n: Node| code[n.byte_range()].split_whitespace().next();
    let mut variables = children_of(interface, "type_parameters");
    variables.extend(children_of(method, "type_parameters"));
    let variables: Vec<&str> = variables.into_iter().filter_map(first_word).collect();
    let is_type = |n: &Node| n.kind() != "modifiers" && !n.kind().ends_with("comment");
    let parameters = children_of(method, "parameters").into_iter();
    let mut signature = vec![name.to_string()];
    for written in parameters.filter_map(|p| children(p).into_iter().find(is_type)) {
        let is_variadic = written
            .parent()
            .is_some_and(|p| p.kind() == "spread_parameter");
        let is_array = is_variadic || written.kind() == "array_type";
        let text = code[written.byte_range()].split(['<', '[']).next();
        let name = text.and_then(|text| text.rsplit('.').next()).map(str::trim);
        let name = name
            .filter(|name| !variables.contains(name))
            .unwrap_or_default();
        signature.push(format!("{name}{}", if is_array { "[]" } else { "" }));
    }
    signature
}

fn children(node: Node) -> Vec<Node> {
    node.named_children(&mut node.walk()).collect()
}

fn children_of<'t>(node: Node<'t>, field: &str) -> Vec<Node<'t>> {
    node.child_by_field_name(field).map_or(vec![], children)
}

fn span_of(node: Node) -> SourceSpan {
    SourceSpan::new(node.start_byte() as u32, node.end_byte() as u32)
}

fn annotations_of(declaration: Node, code: &str) -> Vec<String> {
    let mut children = children(declaration).into_iter();
    let modifiers = children.find(|c| c.kind() == "modifiers");
    modifiers.map_or(vec![], |m| get_annotations_from_modifiers(m, code))
}

/// `url` when a literal, else `http://<name>`; plus `path`. `${property}` placeholders
/// count as absent.
fn feign_host(type_annotations: &[String]) -> Option<String> {
    let annot = type_annotations
        .iter()
        .find(|a| is_named(a, "@FeignClient"))?;
    let args = annotation_args(annot);
    let attr = |key: &str| {
        args.iter()
            .filter_map(|a| named_arg(a))
            .find(|(name, _)| *name == key)
            .and_then(|(_, value)| concrete_literal(value))
    };
    let positional = args
        .first()
        .filter(|a| named_arg(a).is_none())
        .and_then(|a| concrete_literal(a));
    let host = match attr("url") {
        Some(url) if url.contains("://") => url.to_string(),
        Some(url) => format!("http://{url}"),
        None => format!("http://{}", attr("name").or(attr("value")).or(positional)?),
    };
    Some(join_url(&host, attr("path").unwrap_or_default()))
}

/// Source text of the interface-level `@RequestMapping` or `@Path` prefix.
// ponytail: first prefix only; Feign interfaces with several prefixes are unseen.
fn interface_prefix(type_annotations: &[String]) -> Option<String> {
    type_annotations
        .iter()
        .find(|a| is_named(a, "@RequestMapping") || is_named(a, "@Path"))
        .and_then(|a| path_values(a).first().map(|v| v.to_string()))
}

/// The string literal in `value`, unless it is a `${property}` placeholder.
fn concrete_literal(value: &str) -> Option<&str> {
    first_string_literal(value).filter(|s| !s.contains("${"))
}

#[cfg(test)]
mod tests {
    use super::{feign_host, interface_prefix};

    fn base(annot: &str) -> Option<String> {
        feign_host(&[annot.to_string()])
    }

    #[test]
    fn host_sources() {
        assert_eq!(
            base(r#"@FeignClient(name = "account-service")"#).as_deref(),
            Some("http://account-service")
        );
        assert_eq!(
            base(r#"@FeignClient("user-service")"#).as_deref(),
            Some("http://user-service")
        );
        assert_eq!(
            base(r#"@FeignClient(value="ITEM-SERVICE", fallback=X.class)"#).as_deref(),
            Some("http://ITEM-SERVICE")
        );
        assert_eq!(
            base(r#"@FeignClient(name = "x", url = "http://rates.example.com")"#).as_deref(),
            Some("http://rates.example.com")
        );
        assert_eq!(
            base(r#"@FeignClient(url = "${rates.url}", name = "rates-client")"#).as_deref(),
            Some("http://rates-client")
        );
        assert_eq!(
            base(r#"@FeignClient(name = "store", path = "/api")"#).as_deref(),
            Some("http://store/api")
        );
        assert_eq!(base(r#"@FeignClient(name = "${svc.name}")"#), None);
        assert_eq!(base("@FeignClient(configuration = C.class)"), None);
        assert_eq!(base(r#"@RequestMapping("/a")"#), None);
    }

    #[test]
    fn interface_request_mapping_prefix() {
        let annotations = |prefix: &str| [format!("@RequestMapping({prefix})")];
        assert_eq!(
            interface_prefix(&annotations(r#""/api/v1""#)).as_deref(),
            Some(r#""/api/v1""#)
        );
        assert_eq!(
            interface_prefix(&annotations("Paths.BASE")).as_deref(),
            Some("Paths.BASE")
        );
        assert_eq!(interface_prefix(&[]), None);
    }
}
