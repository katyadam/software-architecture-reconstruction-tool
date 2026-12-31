//! The base url of a client in front of the path of its request.

use models::ir::ast::Expr;
use statix::java::client_bases::{CLIENTS, client_base_text};

use super::uri_generator::{host_and_path, is_loopback};

/// Stands between the two in a URL template. No operand is just this.
const BASE: &str = " + $ + ";

/// The template of a request with `path` on `client`, as written.
pub fn with_base(client: &str, path: &str) -> String {
    match client_base_text(client) {
        Some(base) => format!("{base}{BASE}{path}"),
        None => path.to_string(),
    }
}

/// The templates of the base url, if it has one, and of the path.
pub(super) fn split_base(template: &str) -> (Option<&str>, &str) {
    let parts = template.split_once(BASE);
    parts.map_or((None, template), |(base, path)| (Some(base), path))
}

/// `path` on `base`, joined like Spring does. `path` alone if it is a full url, or if the host of
/// `base` is not known or that of a local run: it does not tell the service.
pub(super) fn join(base: &str, path: &str) -> String {
    let (host, base_path) = host_and_path(base);
    let is_known = base.contains("://") && !host.is_empty() && !host.contains(['{', '(']);
    let is_full = path.split('/').next().is_some_and(|s| s.ends_with(':'));
    if !is_known || is_loopback(host) || is_full {
        return path.to_string();
    }
    match path.chars().next() {
        Some('/') => format!("{}{path}", base.trim_end_matches('/')),
        // `http://shop` + `items`, but `http://shop/api` + `items` is `/apiitems`.
        Some(first) if first != '{' && base_path.is_empty() => {
            format!("{}/{path}", base.trim_end_matches('/'))
        }
        _ => format!("{base}{path}"),
    }
}

/// Is `expr` a call on an HTTP client? The client has the text of its base url, which the evaluator
/// would take for the result. `type_of`: the declared type of a variable.
pub(super) fn is_response(expr: &Expr, type_of: &dyn Fn(&Expr) -> Option<String>) -> bool {
    let mut start = expr;
    while let Expr::Call {
        receiver: Some(receiver),
        ..
    } = start
    {
        start = receiver;
    }
    let written = type_of(start).filter(|_| !std::ptr::eq(start, expr));
    written.is_some_and(|t| CLIENTS.contains(&t.as_str()) || t == "RestTemplate")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joined_like_spring() {
        for (base, path, expected) in [
            ("http://b:80", "/a", "http://b:80/a"),
            ("http://b/", "/a", "http://b/a"),
            ("http://b", "a", "http://b/a"),
            ("http://b/api", "/a", "http://b/api/a"),
            ("http://b/api/", "a", "http://b/api/a"),
            ("http://b/api", "a", "http://b/apia"),
            ("http://b", "{path}/a", "http://b{path}/a"),
            ("http://b", "", "http://b"),
            ("http://b", "https://c/a", "https://c/a"),
            ("http://b", "/a?to=http://c", "http://b/a?to=http://c"),
            ("{base}", "/a", "/a"),
            ("http://{host}/api", "/a", "/a"),
            ("http://localhost:81/api", "/a", "/a"),
            ("WebClient.create()", "/a", "/a"),
        ] {
            assert_eq!(join(base, path), expected, "{base} {path}");
        }
    }
}
