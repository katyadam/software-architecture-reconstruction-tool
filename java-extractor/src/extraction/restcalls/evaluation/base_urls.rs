//! The base url of a client in front of the path of its request.

use models::ir::ast::Expr;
use statix::java::client_bases::{TYPES, client_base_text};
use statix::java::uri_calls::ON_BASE;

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
    if let Some((authority, path)) = path.split_once(ON_BASE) {
        return join_lambda(base, authority, path);
    }
    let is_full = path.split('/').next().is_some_and(|s| s.ends_with(':'));
    if !is_known(base) || is_full || path.starts_with('{') {
        return path.to_string();
    }
    append(base, path)
}

/// `path` from a lambda, which is no full url, on `base` with the host and port in `authority`.
fn join_lambda(base: &str, authority: &str, path: &str) -> String {
    // An unknown host can have any text in it.
    let is_split = is_known(base) || !base.contains('{');
    let parts = base.split_once("://").filter(|_| is_split);
    let (scheme, rest) = parts.unwrap_or(("http", ""));
    let (old, base_path) = rest.split_once('/').unwrap_or((rest, ""));
    let old = old.rsplit('@').next().unwrap_or(old);
    let [new, old] = [authority, old].map(|a| a.split_once(':').unwrap_or((a, "")));
    let either = |new, old| if new == "" { old } else { new };
    let (host, port) = (either(new.0, old.0), either(new.1, old.1));
    let (base_path, path) = match path.strip_prefix(ON_BASE) {
        Some(path) => ("", path),
        None => (base_path, path),
    };
    let after = |sign, part: &str| match part {
        "" => String::new(),
        part => format!("{sign}{part}"),
    };
    let (port, base_path) = (after(":", port), after("/", base_path));
    let rooted = after("/", path.trim_start_matches('/'));
    let base = format!("{scheme}://{host}{port}{base_path}");
    match is_known(&base) {
        true if path.starts_with('{') => append(&base, &rooted),
        true => append(&base, path),
        false => rooted,
    }
}

fn append(base: &str, path: &str) -> String {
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
            ("http://b:80/api", "$|/a", "http://b:80/api/a"),
            ("http://b/api", "$|{p}/a", "http://b/api/{p}/a"),
            ("http://b:80/api", "$|$|/a", "http://b:80/a"),
            ("http://b:80/api", "c$|/a", "http://c:80/api/a"),
            ("http://b:80/api", ":81$|/a", "http://b:81/api/a"),
            ("{base}", "c:81$|a", "http://c:81/a"),
            ("http://b", "{h}$|/a", "/a"),
            ("{base}", "$|{p}/a", "/{p}/a"),
            ("{base}", "$|//a", "/a"),
            ("{base}", "$|", ""),
            ("http://b", "$|", "http://b"),
            (r#"{env.get("u", "http://b")}"#, "c$|/a", "http://c/a"),
            ("http://localhost:80/api", "c$|/a", "http://c:80/api/a"),
            ("http://u:p@b:80/api", "c$|/a", "http://c:80/api/a"),
        ] {
            assert_eq!(join(base, path), expected, "{base} {path}");
        }
    }
}
