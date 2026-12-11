use std::sync::OnceLock;

use models::{Endpoint, RestCall, source_code::SourceSpan};
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

use crate::extraction::{
    endpoints::annotations::{
        annotation_args, are_annotations_specifying_endpoint, expand_annotations, extract_uris,
        first_string_literal, get_annotations_from_modifiers, is_named, named_arg,
    },
    queries::FEIGN_METHODS_QUERY,
};

/// Spring Cloud OpenFeign: every mapping-annotated method of a `@FeignClient`
/// interface is a REST call to `<url | http://name><path><mapping>`.
/// Pass 1: needs the annotations, which only the syntax tree has.
pub fn identify_feign_calls(code: &str, tree: &Tree, file_path: &str) -> Vec<RestCall> {
    static QUERY: OnceLock<Query> = OnceLock::new();
    let query = QUERY.get_or_init(|| {
        Query::new(&tree_sitter_java::LANGUAGE.into(), FEIGN_METHODS_QUERY)
            .expect("Failed to compile Java Feign Query")
    });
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
        let Some(base) = feign_base_url(&get_annotations_from_modifiers(type_mods, code)) else {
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
            function_hash: statix::strings::hash_text(&code[method.byte_range()]),
            file_path: file_path.to_string(),
            source_span: SourceSpan::new(method.start_byte() as u32, method.end_byte() as u32),
            ..Default::default()
        };
        calls.extend(mapped_calls(&rest_call, &base, &annotations));
    }
    calls
}

/// One call per (verb, path) of the method's mapping, read by the endpoint parser.
fn mapped_calls(template: &RestCall, base: &str, annotations: &[String]) -> Vec<RestCall> {
    expand_annotations(Endpoint::default(), annotations)
        .into_iter()
        .map(|mapping| RestCall {
            http_method: mapping.http_method,
            // ponytail: a non-literal mapping (`Paths.X`) is kept raw inside the literal;
            // emit it as a concatenation operand if Feign clients with constant paths show up.
            target_uri: format!("\"{}\"", join_path(base, &mapping.uri)),
            ..template.clone()
        })
        .collect()
}

/// `url` when a literal, else `http://<name>`; plus `path` and any interface-level
/// `@RequestMapping` prefix. `${property}` placeholders count as absent.
fn feign_base_url(type_annotations: &[String]) -> Option<String> {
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
    // ponytail: first prefix only; Feign interfaces with several prefixes are unseen.
    let prefix = type_annotations
        .iter()
        .find(|a| is_named(a, "@RequestMapping"))
        .and_then(|a| extract_uris(a).into_iter().next())
        .unwrap_or_default();
    let base = join_path(&host, attr("path").unwrap_or_default());
    Some(join_path(&base, &prefix))
}

/// The string literal in `value`, unless it is a `${property}` placeholder.
fn concrete_literal(value: &str) -> Option<&str> {
    first_string_literal(value).filter(|s| !s.contains("${"))
}

/// `a/` + `/b` -> `a/b`; `a` + `/` -> `a/` (an explicit root mapping stays); empty `b` leaves `a`.
fn join_path(a: &str, b: &str) -> String {
    if b.is_empty() {
        return a.to_string();
    }
    format!("{}/{}", a.trim_end_matches('/'), b.trim_start_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::{feign_base_url, join_path};

    fn base(annot: &str) -> Option<String> {
        feign_base_url(&[annot.to_string()])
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
        let annotations = [
            r#"@FeignClient("store")"#.to_string(),
            r#"@RequestMapping("/api/v1")"#.to_string(),
        ];
        assert_eq!(
            feign_base_url(&annotations).as_deref(),
            Some("http://store/api/v1")
        );
    }

    #[test]
    fn joins_slashes() {
        assert_eq!(join_path("http://a/", "/b"), "http://a/b");
        assert_eq!(join_path("http://a", "b"), "http://a/b");
        assert_eq!(join_path("http://a", ""), "http://a");
        assert_eq!(join_path("http://a", "/"), "http://a/");
    }
}
