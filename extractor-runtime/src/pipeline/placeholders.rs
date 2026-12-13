//! Post-Pass-3 step: `${...}` placeholders in message edges, resolved through
//! per-module property scopes. Language-neutral; each language adapter
//! contributes scopes (only Java has property files today).

use std::collections::HashMap;
use std::path::PathBuf;

use models::MessageEdge;
use models::ir::evaluted::EvaluatedIR;
use models::placeholders::PropertyScopes;

/// Scopes for the project files `paths`, read from disk.
pub fn scopes(paths: &[PathBuf]) -> PropertyScopes {
    java_extractor::extraction::properties::scopes(paths)
}

/// Scopes for in-memory `(path, text)` files.
pub fn scopes_in_memory(files: &[(String, String)]) -> PropertyScopes {
    let paths: Vec<String> = files.iter().map(|(p, _)| p.replace('\\', "/")).collect();
    let texts: HashMap<String, &str> = files
        .iter()
        .map(|(p, t)| (p.replace('\\', "/"), t.as_str()))
        .collect();
    java_extractor::extraction::properties::scopes_with(&paths, |p| {
        texts.get(p).map(|t| t.to_string())
    })
}

/// Rewrites every message edge's destination fields in its file's scope.
/// Unresolved placeholders become their default or bare key.
pub fn resolve_message_edges(ir: &mut EvaluatedIR, scopes: &PropertyScopes) {
    for edge in &mut ir.message_edges {
        resolve_edge(edge, scopes);
    }
}

fn resolve_edge(edge: &mut MessageEdge, scopes: &PropertyScopes) {
    let file = edge.file_path.clone();
    let resolve = |v: &mut String| *v = scopes.resolve(&file, v);
    resolve(&mut edge.destination);
    for field in [
        &mut edge.topic,
        &mut edge.queue,
        &mut edge.exchange,
        &mut edge.routing_key,
    ] {
        if let Some(v) = field.as_mut() {
            resolve(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use models::{CommunicationProtocol, MessageDestinationKind, MessageRole};

    fn edge(file: &str, topic: &str) -> MessageEdge {
        MessageEdge {
            protocol: CommunicationProtocol::Kafka,
            role: MessageRole::Producer,
            destination_kind: MessageDestinationKind::Topic,
            destination: topic.into(),
            exchange: None,
            routing_key: None,
            queue: None,
            topic: Some(topic.into()),
            handler: None,
            function_name: String::new(),
            function_hash: String::new(),
            call_arguments: vec![],
            file_path: file.into(),
        }
    }

    #[test]
    fn shared_properties_resolve_edges() {
        let pom = |n: &str, d: &str| {
            format!(
                "<project><artifactId>{n}</artifactId><dependencies><dependency><artifactId>{d}</artifactId></dependency></dependencies></project>"
            )
        };
        let files = vec![
            ("p/order/pom.xml".to_string(), pom("order", "common")),
            ("p/common/pom.xml".to_string(), pom("common", "x")),
            (
                "p/common/src/main/resources/shared.properties".to_string(),
                "topic.name.order=t_order".to_string(),
            ),
        ];
        let scopes = scopes_in_memory(&files);
        let mut ir = EvaluatedIR {
            message_edges: vec![
                edge("p/order/src/main/java/P.java", "${topic.name.order}"),
                edge("p/stock/src/main/java/S.java", "${topic.name.order}"),
            ],
            ..Default::default()
        };
        resolve_message_edges(&mut ir, &scopes);
        let got: Vec<_> = ir
            .message_edges
            .iter()
            .map(|e| (e.destination.as_str(), e.topic.as_deref()))
            .collect();
        let want = vec![
            ("t_order", Some("t_order")),
            ("topic.name.order", Some("topic.name.order")),
        ];
        assert_eq!(got, want);
    }
}
