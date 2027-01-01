//! Post-Pass-3 step: `${...}` placeholders in message edges, resolved through
//! per-module property scopes. Language-neutral; each language adapter
//! contributes scopes (only Java has property files today).

use std::collections::HashMap;
use std::path::PathBuf;

use env_scraper::ScopedEnv;
use models::ir::evaluted::EvaluatedIR;
use models::ir::syntax::FileRecord;
use models::placeholders::{OPEN, Properties, PropertyScopes, expand_known};
use models::{DestinationField, MessageEdge, UnresolvedField};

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

/// Completes values, message edges and endpoints that depend on the configuration of their module,
/// and removes the edges and endpoints that it does not bind or serve.
pub fn bind_configuration(records: &mut [FileRecord], scopes: &PropertyScopes) {
    java_extractor::extraction::spring_values::bind(records, scopes);
    java_extractor::extraction::objects::client_beans::bind(records, scopes);
    java_extractor::extraction::endpoints::spring_data_rest::bind(records, scopes);
    java_extractor::extraction::message_edges::stream_bindings::bind(records, scopes);
}

/// Gives declared HTTP clients the urls that the configuration of their module and `deployed`, see
/// [`deployed_values`], set.
pub fn bind_clients(
    records: &mut [FileRecord],
    scopes: &PropertyScopes,
    deployed: (&ScopedEnv, &HashMap<String, String>),
) {
    let values_of = |file: &str| deployed_values(file, scopes, deployed).to_vec();
    java_extractor::extraction::restcalls::identification::declared_clients::microprofile::bind(
        records, &values_of,
    );
}

/// What a setting in the module of `file` can refer to: its other settings and the environment.
/// An example of a value is only in the second ones, as it counts only where the settings have no
/// default. The `constants` that `env` does not have are the user's, and win.
pub(super) fn deployed_values(
    file: &str,
    scopes: &PropertyScopes,
    (env, constants): (&ScopedEnv, &HashMap<String, String>),
) -> [Properties; 2] {
    let user = constants.iter().filter(|(name, _)| !env.contains(name));
    let user: Properties = user.map(|(k, v)| (k.clone(), v.clone())).collect();
    let own = scopes.scope(file).cloned().unwrap_or_default();
    let (read, examples) = (env.lookups(file), env.stand_ins(file));
    // One with an unknown value refers to itself, so that no default counts.
    let open = |name: &str| format!("{OPEN}{name}}}");
    [false, true].map(|with_examples| {
        let read = read.iter();
        let read = read.filter(|(k, _)| with_examples || !examples.contains(k.as_str()));
        let read = read.map(|(k, v)| (k.clone(), v.clone().unwrap_or_else(|| open(k))));
        read.chain(own.clone()).chain(user.clone()).collect()
    })
}

/// Rewrites every message edge's destination fields in its file's scope.
/// A placeholder without a value becomes its default or stays, marked as unresolved: its key is
/// no topic.
pub fn resolve_message_edges(ir: &mut EvaluatedIR, scopes: &PropertyScopes) {
    for edge in &mut ir.message_edges {
        java_extractor::extraction::message_edges::stream_bindings::bridge(edge);
        resolve_edge(edge, scopes);
    }
}

fn resolve_edge(edge: &mut MessageEdge, scopes: &PropertyScopes) {
    let file = edge.file_path.clone();
    let resolve = |raw: &str| expand_known(raw, scopes.scope(&file));
    edge.destination = resolve(&edge.destination);
    for field in DestinationField::ALL {
        let Some(raw) = edge.field(field).filter(|v| v.contains(OPEN)) else {
            continue;
        };
        let value = resolve(raw);
        let resolved = scopes.resolves(&file, raw);
        // Around other source text a placeholder does not tell the whole value.
        let whole = raw.starts_with(OPEN) && raw.ends_with('}');
        *edge.field_mut(field) = Some(value);
        if !resolved && edge.unresolved(field).is_none() {
            let mark = UnresolvedField {
                field,
                definition: None,
                guess: false,
                known_part: None,
            };
            edge.mark(field, Some(mark));
        } else if resolved && whole {
            edge.mark(field, None);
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
            unresolved: vec![],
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
        // Pass 3 marks a constant that holds a placeholder.
        ir.message_edges[0].mark(
            DestinationField::Topic,
            Some(UnresolvedField {
                field: DestinationField::Topic,
                definition: None,
                guess: false,
                known_part: None,
            }),
        );
        resolve_message_edges(&mut ir, &scopes);
        let got: Vec<_> = ir
            .message_edges
            .iter()
            .map(|e| {
                let known = e.unresolved.is_empty();
                (e.destination.as_str(), e.topic.as_deref(), known)
            })
            .collect();
        let want = vec![
            ("t_order", Some("t_order"), true),
            ("${topic.name.order}", Some("${topic.name.order}"), false),
        ];
        assert_eq!(got, want);
    }
}
