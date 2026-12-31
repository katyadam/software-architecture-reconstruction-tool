//! The base url of a client in front of the path of its request.

use models::ir::ast::Expr;
use statix::java::client_bases::{TYPES, client_base_text};

use super::uri_generator::{host_and_path, is_loopback};
use crate::extraction::restcalls::identification::client_types::is_library_client;

/// Stands between the two in a URL template. No operand is just this.
pub(super) const BASE: &str = " + $ + ";

/// The template of a request with `path` on `client`, as written.
pub fn with_base(client: &str, path: &str) -> String {
    let base = client_base_text(client).map(|base| base + BASE);
    base.unwrap_or_default() + path
}

/// Does `base` tell the service? Not without a known host, or with that of a local run.
pub(super) fn is_known(base: &str) -> bool {
    let (host, scheme) = (host_and_path(base).0, base.split_once("://").map(|s| s.0));
    let is_url = scheme.is_some_and(|s| !s.is_empty() && s.chars().all(char::is_alphanumeric));
    is_url && !host.is_empty() && !host.contains('{') && !is_loopback(host)
}

/// `path` on `base`, joined like Spring does. `path` alone if it is or can be a full url, or if
/// `base` is not known.
pub(super) fn join(base: &str, path: &str) -> String {
    let is_full = path.split('/').next().is_some_and(|s| s.ends_with(':'));
    if !is_known(base) || is_full || path.starts_with('{') {
        return path.to_string();
    }
    // `http://shop` + `items` gets a slash, but `http://shop/api` + `items` is `/apiitems`.
    let is_host = host_and_path(base).1.is_empty() && !path.is_empty();
    match path.strip_prefix('/').or(is_host.then_some(path)) {
        Some(path) => format!("{}/{path}", base.trim_end_matches('/')),
        None => format!("{base}{path}"),
    }
}

/// The value of `expr`, if it is a call on an HTTP client or its builder: the variable with the
/// same base url, or nothing for a request. `type_of`: the declared type of a variable.
pub(super) fn client_value(expr: &Expr, type_of: &dyn Fn(&Expr) -> Option<String>) -> Option<Expr> {
    let (mut start, mut outer, mut is_client) = (expr, "", true);
    while let Expr::Call {
        name,
        receiver: Some(receiver),
        ..
    } = start
    {
        // It gives a client, which only `mutate()` makes a builder again.
        is_client &= name != "build" || matches!(outer, "" | "mutate");
        (start, outer) = (receiver, name);
    }
    let written = type_of(start).filter(|_| !outer.is_empty())?;
    let class = written.strip_suffix(".Builder").unwrap_or(&written);
    (TYPES.contains(&class) || is_library_client(class)).then_some(())?;
    let is_same = is_client && (written.ends_with("Builder") || outer == "mutate");
    Some(if is_same { start.clone() } else { Expr::Empty })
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
            ("http://b", "{path}/a", "{path}/a"),
            ("http://b", "", "http://b"),
            ("http://b", "https://c/a", "https://c/a"),
            ("http://b", "/a?to=http://c", "http://b/a?to=http://c"),
            ("{base}", "/a", "/a"),
            ("http://{host}/api", "/a", "/a"),
            ("http://localhost:81/api", "/a", "/a"),
            ("WebClient.create()", "/a", "/a"),
            (r#"{env.get("u", "http://b")}"#, "/a", "/a"),
        ] {
            assert_eq!(join(base, path), expected, "{base} {path}");
        }
    }
}
