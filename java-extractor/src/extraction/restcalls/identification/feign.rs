use std::sync::OnceLock;

use models::{Endpoint, RestCall, ir::syntax::DeclaredTypes, source_code::SourceSpan};
use statix::strings::join_url;
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

use crate::extraction::{
    constants::qualify,
    enclosing_lookup::get_hashed_node_value,
    endpoints::{
        annotations::{
            annotation_args, are_annotations_specifying_endpoint, expand_annotations,
            first_string_literal, get_annotations_from_modifiers, is_named, is_string_literal,
            named_arg, path_values,
        },
        declaring_type::declaring_type,
    },
    queries::FEIGN_METHODS_QUERY,
};

/// Spring Cloud OpenFeign: every mapping-annotated method of a `@FeignClient`
/// interface is a REST call to `<url | http://name><path><mapping>`.
/// Pass 1: needs the annotations, which only the syntax tree has.
pub fn identify_feign_calls(
    code: &str,
    tree: &Tree,
    file_path: &str,
    types: &DeclaredTypes,
) -> Vec<RestCall> {
    let query = feign_methods_query();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
    let mut calls = Vec::new();
    while let Some(m) = matches.next() {
        let node = |name: &str| {
            let index = query.capture_index_for_name(name)?;
            m.captures.iter().find(|c| c.index == index).map(|c| c.node)
        };
        let (Some(type_mods), Some(method)) = (node("type_modifiers"), node("callable")) else {
            continue;
        };
        let Some(base) = feign_base(&get_annotations_from_modifiers(type_mods, code)) else {
            continue;
        };
        let text = |n: Option<Node>| n.map(|n| &code[n.byte_range()]).unwrap_or_default();
        let header = format!(
            "{} {}{}",
            text(node("return_type")),
            text(node("callable_name")),
            statix::strings::normalize_whitespace(text(node("callable_params")))
        );
        let annotations = node("modifiers")
            .map(|n| get_annotations_from_modifiers(n, code))
            .unwrap_or_default();
        if !are_annotations_specifying_endpoint(&annotations) {
            continue;
        }
        let rest_call = RestCall {
            function_name: header,
            function_hash: get_hashed_node_value(method, code),
            file_path: file_path.to_string(),
            source_span: SourceSpan::new(method.start_byte() as u32, method.end_byte() as u32),
            ..Default::default()
        };
        let mut mapped = mapped_calls(&rest_call, &base, &annotations);
        let client = declaring_type(method, code).map_or(String::new(), |t| t.path);
        for part in mapped.iter_mut().flat_map(|c| &mut c.uri_parts) {
            *part = qualify(part, &client, types);
        }
        calls.extend(mapped);
    }
    calls
}

fn feign_methods_query() -> &'static Query {
    static QUERY: OnceLock<Query> = OnceLock::new();
    QUERY.get_or_init(|| {
        Query::new(&tree_sitter_java::LANGUAGE.into(), FEIGN_METHODS_QUERY)
            .expect("Failed to compile Java Feign Query")
    })
}

/// One call per (verb, path) of the method's mapping, read by the endpoint parser.
/// `base`: source text of the parts before the method's path.
fn mapped_calls(template: &RestCall, base: &[String], annotations: &[String]) -> Vec<RestCall> {
    expand_annotations(Endpoint::default(), annotations)
        .into_iter()
        .map(|mapping| {
            let mut parts = base.to_vec();
            parts.push(mapping.uri_expr.unwrap_or(format!("\"{}\"", mapping.uri)));
            // Fallback if a constant stays unresolved: its text, inside the literal.
            let raw = parts
                .iter()
                .map(|p| first_string_literal(p).unwrap_or(p))
                .fold(String::new(), |url, part| join_url(&url, part));
            let is_plain = parts.iter().all(|p| is_string_literal(p));
            RestCall {
                http_method: mapping.http_method,
                target_uri: format!("\"{raw}\""),
                uri_parts: if is_plain { vec![] } else { parts },
                ..template.clone()
            }
        })
        .collect()
}

/// Source text of the URL parts all calls of a client share: host, interface prefix.
fn feign_base(type_annotations: &[String]) -> Option<Vec<String>> {
    let host = feign_host(type_annotations)?;
    let parts = [format!("\"{host}\"")].into_iter();
    Some(parts.chain(interface_prefix(type_annotations)).collect())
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

/// Source text of the interface-level `@RequestMapping` prefix.
// ponytail: first prefix only; Feign interfaces with several prefixes are unseen.
fn interface_prefix(type_annotations: &[String]) -> Option<String> {
    type_annotations
        .iter()
        .find(|a| is_named(a, "@RequestMapping"))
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
