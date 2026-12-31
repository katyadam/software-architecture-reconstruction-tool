//! The base url of a client in front of the path of its request.

use models::ir::ast::Expr;
use statix::java::client_bases::{TYPES, client_base_text};

use super::uri_generator::{host_and_path, is_loopback};
use crate::extraction::restcalls::identification::client_types::is_library_client;

/// Stands between the two in a URL template. No operand is just this.
pub(super) const BASE: &str = " + $ + ";

/// The template of a request with `path` on `client`, as written.
pub fn with_base(client: &str, path: &str) -> String {
    match client_base_text(client) {
        Some(base) => format!("{base}{BASE}{path}"),
        None => path.to_string(),
    }
}

/// `path` on `base`, joined like Spring does. `path` alone if it is or can be a full url, or if the
/// host of `base` is not known or that of a local run: it does not tell the service.
pub(super) fn join(base: &str, path: &str) -> String {
    let (host, base_path) = host_and_path(base);
    let scheme = base.split_once("://").map_or("", |(scheme, _)| scheme);
    let is_url = !scheme.is_empty() && scheme.chars().all(char::is_alphanumeric);
    let is_known = is_url && !host.is_empty() && !host.contains('{') && !is_loopback(host);
    let is_full = path.split('/').next().is_some_and(|s| s.ends_with(':'));
    if !is_known || is_full || path.starts_with('{') {
        return path.to_string();
    }
    let trimmed = base.trim_end_matches('/');
    match path.starts_with('/') {
        true => format!("{trimmed}{path}"),
        // `http://shop` + `items`, but `http://shop/api` + `items` is `/apiitems`.
        false if base_path.is_empty() && !path.is_empty() => format!("{trimmed}/{path}"),
        false => format!("{base}{path}"),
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
    if !TYPES.contains(&class) && !is_library_client(class) {
        return None;
    }
    let is_builder = written.ends_with("Builder") || outer == "mutate";
    let same = (is_client && is_builder).then(|| start.clone());
    Some(same.unwrap_or(Expr::Empty))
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
