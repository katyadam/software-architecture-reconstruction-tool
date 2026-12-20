//! Post-Pass-3 step: a module's configured context path prefixes its endpoint
//! URIs. Language-neutral; the language adapter names the property keys.

use models::ir::evaluted::EvaluatedIR;
use models::placeholders::{PropertyScopes, expand};

/// Prepends each endpoint's module context path, placeholders resolved.
pub fn apply_context_paths(ir: &mut EvaluatedIR, scopes: &PropertyScopes) {
    for e in &mut ir.endpoints {
        let Some(props) = scopes.scope(&e.file_path) else {
            continue;
        };
        let Some(raw) = java_extractor::extraction::properties::context_path(props) else {
            continue;
        };
        // An unresolved placeholder expands to its bare key, never to a path.
        let prefix = expand(raw, Some(props));
        if prefix.starts_with('/') {
            e.uri = join(&prefix, &e.uri);
        }
    }
}

/// `prefix` + `uri` with one `/` between; a root or empty prefix keeps `uri`.
fn join(prefix: &str, uri: &str) -> String {
    let prefix = prefix.trim().trim_matches('/');
    if prefix.is_empty() {
        return uri.to_string();
    }
    match uri.trim_start_matches('/') {
        "" => format!("/{prefix}"),
        rest => format!("/{prefix}/{rest}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::placeholders::scopes_in_memory;
    use models::Endpoint;

    #[test]
    fn join_is_slash_safe() {
        assert_eq!(
            join("/statistics", "/{accountName}"),
            "/statistics/{accountName}"
        );
        assert_eq!(join("/accounts/", "/"), "/accounts");
        assert_eq!(join("/", "/x"), "/x");
    }

    #[test]
    fn shared_config_file_sets_context_path() {
        let pom = |n: &str| format!("<project><artifactId>{n}</artifactId></project>");
        let files = vec![
            ("p/config/pom.xml".to_string(), pom("config")),
            (
                "p/config/src/main/resources/bootstrap.yml".to_string(),
                "spring.cloud.config.server.native.search-locations: classpath:/shared".into(),
            ),
            (
                "p/config/src/main/resources/shared/statistics-service.yml".to_string(),
                "server:\n  servlet:\n    context-path: ${CP:/statistics}".into(),
            ),
            ("p/stats/pom.xml".to_string(), pom("stats")),
            (
                "p/stats/src/main/resources/bootstrap.yml".to_string(),
                "spring:\n  application:\n    name: statistics-service".into(),
            ),
            ("p/other/pom.xml".to_string(), pom("other")),
            (
                "p/other/src/main/resources/application.yml".to_string(),
                "server.servlet.context-path: ${UNSET}".into(),
            ),
        ];
        let scopes = scopes_in_memory(&files);
        let ep = |file: &str| Endpoint {
            uri: "/{accountName}".into(),
            file_path: file.into(),
            ..Default::default()
        };
        let mut ir = EvaluatedIR {
            endpoints: vec![
                ep("p/stats/src/main/java/C.java"),
                ep("q/D.java"),
                ep("p/other/src/main/java/E.java"),
            ],
            ..Default::default()
        };
        apply_context_paths(&mut ir, &scopes);
        let uris: Vec<_> = ir.endpoints.iter().map(|e| e.uri.as_str()).collect();
        assert_eq!(
            uris,
            vec![
                "/statistics/{accountName}",
                "/{accountName}",
                "/{accountName}"
            ]
        );
    }
}
