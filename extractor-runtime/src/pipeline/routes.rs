//! Gateway and proxy routes from configuration. Language-neutral: each format's
//! adapter finds them; here only `${...}` in targets and paths is resolved, through the
//! route's property scope with scraped env values underneath.

use std::collections::HashMap;
use std::path::PathBuf;

use env_scraper::ScopedEnv;
use models::placeholders::{Properties, PropertyScopes, expand_known};
use models::{ConfigRoute, RouteTarget};

/// Every route of the project files `paths`, targets and paths resolved.
pub fn collect(paths: &[PathBuf], scopes: &PropertyScopes, env: &ScopedEnv) -> Vec<ConfigRoute> {
    let mut routes = java_extractor::extraction::gateway_routes::routes(paths);
    routes.extend(deployment_routes(paths));
    for r in &mut routes {
        let env = env.for_file(&scope_file(r));
        resolve(r, scopes, &env);
    }
    routes
}

/// nginx and Envoy routes, from files of a candidate name only.
fn deployment_routes(paths: &[PathBuf]) -> Vec<ConfigRoute> {
    paths
        .iter()
        .filter_map(|p| p.to_str().map(|s| s.replace('\\', "/")))
        .filter(|p| env_scraper::routes::is_candidate(p))
        .filter_map(|p| {
            Some(env_scraper::routes::routes(
                &p,
                &std::fs::read_to_string(&p).ok()?,
            ))
        })
        .flatten()
        .collect()
}

/// Path that decides which properties and env values a route sees.
fn scope_file(route: &ConfigRoute) -> String {
    match &route.owner_root {
        Some(root) => format!("{root}/"),
        None => route.file_path.clone(),
    }
}

fn resolve(route: &mut ConfigRoute, scopes: &PropertyScopes, env: &HashMap<String, String>) {
    let file = scope_file(route);
    let mut props: Properties = env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    props.extend(scopes.scope(&file).cloned().unwrap_or_default());
    if let Some(path) = &mut route.path {
        *path = expand_known(path, Some(&props));
    }
    match &mut route.target {
        RouteTarget::ServiceId(v) | RouteTarget::Url(v) => {
            *v = expand_bare(&expand_known(v, Some(&props)), env)
        }
        RouteTarget::Discovered => {}
    }
}

/// Shell-style `$NAME` replaced by its env value; unknown names (nginx's
/// `$host`, say) stay as written.
fn expand_bare(raw: &str, env: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let len = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        match env.get(&after[..len]).filter(|_| len > 0) {
            Some(value) => out.push_str(value),
            None => out.push_str(&rest[at..at + 1 + len]),
        }
        rest = &after[len..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(file: &str, target: &str) -> ConfigRoute {
        ConfigRoute {
            file_path: file.into(),
            owner_root: None,
            path: None,
            hint: Default::default(),
            framework: "envoy".into(),
            target: RouteTarget::Url(target.into()),
        }
    }

    #[test]
    fn scope_over_env() {
        let mut scopes = PropertyScopes::default();
        scopes.add(
            "p/gw",
            Properties::from([("c.url".into(), "http://customer:8080".into())]),
        );
        let env = HashMap::from([("HOST".to_string(), "frontend".to_string())]);
        let mut a = route("p/gw/src/main/resources/application.yml", "${c.url}");
        let mut b = route("p/proxy/envoy.yaml", "http://${HOST}:80");
        a.path = Some("${c.url}/${none}".into());
        resolve(&mut a, &scopes, &env);
        assert_eq!(a.path.as_deref(), Some("http://customer:8080/${none}"));
        resolve(&mut b, &scopes, &env);
        assert_eq!(a.target, RouteTarget::Url("http://customer:8080".into()));
        assert_eq!(b.target, RouteTarget::Url("http://frontend:80".into()));
        // The matcher must see that the host is not known.
        let mut c = route("p/proxy/envoy.yaml", "http://${NONE}:80");
        resolve(&mut c, &scopes, &env);
        assert_eq!(c.target, RouteTarget::Url("http://${NONE}:80".into()));
    }

    #[test]
    fn bare_env_names() {
        let env = HashMap::from([("API_HOST".to_string(), "api-gateway".to_string())]);
        assert_eq!(
            expand_bare("http://$API_HOST:80/$host", &env),
            "http://api-gateway:80/$host"
        );
    }
}
