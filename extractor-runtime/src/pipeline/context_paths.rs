//! Paths in front of all endpoints of an application or module. Language-neutral; the language
//! adapter reads the code and names the property keys.

use models::Endpoint;
use models::configuration::ServiceDescription;
use models::ir::evaluted::EvaluatedIR;
use models::ir::project::ProjectIR;
use models::placeholders::{OPEN, PropertyScopes, expand_known};

/// Post-Pass-2 step: the paths that the code gives its applications.
pub fn apply_application_paths(project: &mut ProjectIR, services: &[ServiceDescription]) {
    java_extractor::extraction::endpoints::application_paths::apply(&mut project.files, services);
}

/// Post-Pass-3 step. Prepends each endpoint's module context path, placeholders resolved.
pub fn apply_context_paths(ir: &mut EvaluatedIR, scopes: &PropertyScopes) {
    for e in &mut ir.endpoints {
        e.bare_uri = without_application(e);
        let Some(props) = scopes.own_scope(&e.file_path) else {
            continue;
        };
        let Some(raw) = java_extractor::extraction::properties::context_path(props) else {
            continue;
        };
        let prefix = expand_known(raw, Some(props));
        if prefix.starts_with('/') && !prefix.contains(OPEN) {
            e.uri = join(&prefix, &e.uri);
            e.bare_uri = e.bare_uri.take().map(|uri| join(&prefix, &uri));
        }
    }
}

/// The URI of `e` without the longest application path that it starts with.
fn without_application(e: &Endpoint) -> Option<String> {
    let paths = e.application_paths.iter();
    let bare = paths.filter_map(|path| e.uri.strip_prefix(path.as_str()));
    bare.filter(|rest| rest.is_empty() || rest.starts_with('/'))
        .min_by_key(|rest| rest.len())
        .map(str::to_string)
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
