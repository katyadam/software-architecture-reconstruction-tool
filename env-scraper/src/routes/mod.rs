//! Proxy routes from deployment config files (nginx, Envoy) as `models::ConfigRoute`.

mod envoy;
mod nginx;

use models::ConfigRoute;

const NGINX_MARK: &str = "proxy_pass";
const NGINX_EXTENSIONS: &[&str] = &[".conf", ".conf.template", ".conf.tmpl"];
const YAML_EXTENSIONS: &[&str] = &[".yaml", ".yml"];

/// Whether `path` may hold proxy routes; cheap, by name only.
pub fn is_candidate(path: &str) -> bool {
    NGINX_EXTENSIONS
        .iter()
        .chain(YAML_EXTENSIONS)
        .any(|e| path.ends_with(e))
}

/// Routes of one file; empty for files of no known proxy format.
pub fn routes(path: &str, text: &str) -> Vec<ConfigRoute> {
    if NGINX_EXTENSIONS.iter().any(|e| path.ends_with(e)) && text.contains(NGINX_MARK) {
        nginx::routes(path, text)
    } else if YAML_EXTENSIONS.iter().any(|e| path.ends_with(e)) && envoy::is_envoy(text) {
        envoy::routes(path, text)
    } else {
        vec![]
    }
}
