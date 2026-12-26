//! `${key}` and `${key:default}` placeholders, resolved per module scope.
//! Language-neutral: adapters supply the scopes, nothing here knows a framework.

use std::collections::BTreeMap;

/// Property key -> value.
pub type Properties = BTreeMap<String, String>;

/// Start of a placeholder.
pub const OPEN: &str = "${";
/// Parts of keys whose values are secret, in lower case and without separators. Not a plain
/// `key`: `routing.key`.
const SECRETS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "credential",
    "passphrase",
    "apikey",
    "accesskey",
    "privatekey",
    "encryptionkey",
    "signingkey",
];
/// Keys with names of channels, like `passwordReset-out-0`.
const BINDINGS: &str = "spring.cloud.stream.bindings.";
/// Bounds nested and self-referencing placeholders.
const MAX_DEPTH: usize = 8;

/// Property scopes by module root; a file belongs to the deepest root above it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PropertyScopes {
    scopes: Vec<(String, Properties)>,
}

impl PropertyScopes {
    /// `root` is a directory, spelled as the file paths that will be resolved.
    pub fn add(&mut self, root: &str, properties: Properties) {
        let root = normalize(root).trim_end_matches('/').to_string();
        self.scopes.push((root, properties));
    }

    pub fn is_empty(&self) -> bool {
        self.scopes.is_empty()
    }

    /// The deepest scope whose root contains `file`.
    pub fn scope(&self, file: &str) -> Option<&Properties> {
        let file = normalize(file);
        self.scopes
            .iter()
            .filter(|(root, _)| {
                file.strip_prefix(root.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
            .max_by_key(|(root, _)| root.len())
            .map(|(_, props)| props)
    }

    /// `raw` with every placeholder replaced in the scope of `file`.
    pub fn resolve(&self, file: &str, raw: &str) -> String {
        expand(raw, self.scope(file))
    }

    /// Whether every placeholder in `raw` has a value or a default in the scope of `file`.
    pub fn resolves(&self, file: &str, raw: &str) -> bool {
        let mut missing = Missing::default();
        expand_at(raw, self.scope(file), 0, &mut missing);
        !missing.any
    }
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/")
}

/// Replaces each placeholder by its value, else its default, else its bare key.
pub fn expand(raw: &str, properties: Option<&Properties>) -> String {
    expand_at(raw, properties, 0, &mut Missing::default())
}

/// Does `text`, like `api.key`, `api-key`, `apiKey` or `API_KEY`, name a secret? Values reach the
/// output and external models, so a secret never becomes one.
fn names_secret(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    let letters = letters.collect::<String>().to_lowercase();
    let last = text.rsplit(['.', '-', '_']).next().unwrap_or_default();
    last.eq_ignore_ascii_case("pass") || SECRETS.iter().any(|secret| letters.contains(secret))
}

/// `http://user:password@host/a?token=x` -> `http://host/a?token=`.
fn without_secrets(text: &str) -> String {
    let parts: Vec<&str> = text.split("://").collect();
    let is_url = parts.len() > 1;
    let cleaned = parts.iter().enumerate().map(|(i, part)| {
        let end = part.find(['/', '?', '#']).unwrap_or(part.len());
        let user = part[..end].rfind('@');
        let user = user.filter(|at| i > 0 || !is_url && part[..*at].contains(':'));
        without_secret_parameters(&part[user.map_or(0, |at| at + 1)..])
    });
    cleaned.collect::<Vec<_>>().join("://")
}

/// `text` with no value for each `name=value` whose name is one of a secret.
fn without_secret_parameters(text: &str) -> String {
    let pairs = text.split_inclusive(['?', '&']);
    let cleaned = pairs.map(|pair| match pair.split_once('=') {
        Some((name, value)) if names_secret(name) => {
            format!("{name}={}", if value.ends_with('&') { "&" } else { "" })
        }
        _ => pair.to_string(),
    });
    cleaned.collect()
}

/// Like `expand`, but a placeholder with neither value nor default stays: `${key}`. What it
/// fills in brings no user information or secret parameter of a URL.
pub fn expand_known(raw: &str, properties: Option<&Properties>) -> String {
    if !raw.contains(OPEN) {
        return raw.to_string();
    }
    let mut missing = Missing {
        keep: true,
        ..Missing::default()
    };
    without_secrets(&expand_at(raw, properties, 0, &mut missing))
}

/// Placeholders with neither value nor default.
#[derive(Default)]
struct Missing {
    any: bool,
    /// Leave them as `${key}` instead of the bare key.
    keep: bool,
}

/// Sets `missing.any` when a placeholder has neither value nor default.
fn expand_at(
    raw: &str,
    properties: Option<&Properties>,
    depth: usize,
    missing: &mut Missing,
) -> String {
    if depth > MAX_DEPTH || !raw.contains(OPEN) {
        missing.any |= raw.contains(OPEN);
        return raw.to_string();
    }
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find(OPEN) {
        out.push_str(&rest[..start]);
        let body = &rest[start + OPEN.len()..];
        let Some(end) = closing(body) else {
            out.push_str(&rest[start..]);
            missing.any = true;
            return out;
        };
        out.push_str(&lookup(&body[..end], properties, depth, missing));
        rest = &body[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Byte offset of the `}` closing a placeholder body.
fn closing(body: &str) -> Option<usize> {
    let mut open = 0usize;
    for (i, c) in body.char_indices() {
        match c {
            '{' => open += 1,
            '}' if open == 0 => return Some(i),
            '}' => open -= 1,
            _ => {}
        }
    }
    None
}

fn lookup(
    body: &str,
    properties: Option<&Properties>,
    depth: usize,
    missing: &mut Missing,
) -> String {
    let (key, default) = split_default(body);
    let mut unknown_key = Missing {
        any: false,
        keep: missing.keep,
    };
    let key = expand_at(key, properties, depth + 1, &mut unknown_key);
    let is_secret = names_secret(&key) && !key.starts_with(BINDINGS);
    let default = default.filter(|_| !is_secret);
    match properties.and_then(|p| p.get(key.trim())) {
        Some(value) if !is_secret => {
            missing.any |= unknown_key.any;
            expand_at(value, properties, depth + 1, missing)
        }
        _ => match default {
            Some(d) => expand_at(d, properties, depth + 1, missing),
            None => {
                missing.any = true;
                match missing.keep {
                    true => format!("{OPEN}{}}}", key.trim()),
                    false => key.trim().to_string(),
                }
            }
        },
    }
}

/// `key:default` split at the first `:` outside nested braces.
fn split_default(body: &str) -> (&str, Option<&str>) {
    let mut open = 0usize;
    for (i, c) in body.char_indices() {
        match c {
            '{' => open += 1,
            '}' => open = open.saturating_sub(1),
            ':' if open == 0 => return (&body[..i], Some(&body[i + 1..])),
            _ => {}
        }
    }
    (body, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> Properties {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn value_found() {
        let p = props(&[("topic.name.order", "t_order")]);
        assert_eq!(expand("${topic.name.order}", Some(&p)), "t_order");
    }

    #[test]
    fn default_and_bare_key() {
        assert_eq!(expand("${missing:fallback}", None), "fallback");
        assert_eq!(expand("${missing}", None), "missing");
        assert_eq!(expand("${a:}", None), "");
    }

    #[test]
    fn embedded_and_nested() {
        let p = props(&[("env", "prod"), ("t", "orders-${env}")]);
        assert_eq!(expand("app.${t}.v1", Some(&p)), "app.orders-prod.v1");
        assert_eq!(expand("${x:${env}}", Some(&p)), "prod");
    }

    #[test]
    fn bare_key_is_not_resolved() {
        let mut scopes = PropertyScopes::default();
        scopes.add("p", props(&[("t", "orders"), ("u", "${env}")]));
        let resolves = |raw: &str| scopes.resolves("p/A.java", raw);
        assert!(resolves("orders") && resolves("${t}") && resolves("${missing:x}"));
        assert!(resolves("${t.${missing}:orders}") && !resolves("${t.${missing}}"));
        assert!(!resolves("${missing}") && !resolves("a.${u}") && !resolves("${t"));
    }

    #[test]
    fn expand_known_keeps_only_placeholders_without_value() {
        let p = props(&[("url", "http://${HOST}:${PORT:80}")]);
        let got = |raw: &str| expand_known(raw, Some(&p));
        assert_eq!(got("${url}/x"), "http://${HOST}:80/x");
        assert_eq!(got("${a.${b}}"), "${a.${b}}");
    }

    #[test]
    fn secrets_have_no_value() {
        for key in "api.key api-key apiKey API_KEY app.secret.value db.passwd x.pwd db.pass authToken my.credentials signing-key"
            .split(' ')
        {
            let p = props(&[(key, "S3CRET"), ("b", &format!("x/${{{key}}}"))]);
            let name = format!("${{{key}}}");
            assert_eq!(expand_known(&name, Some(&p)), name);
            assert_eq!(expand_known("${b}", Some(&p)), format!("x/{name}"));
            assert_eq!(expand_known(&format!("${{{key}:S3CRET}}"), None), name);
        }
        let p = props(&[
            ("routing.key", "a"),
            ("routing-key", "b"),
            ("u", "http://me:S3@h:80/x"),
        ]);
        let got = |raw: &str| expand_known(raw, Some(&p));
        assert_eq!(
            got("${routing.key} ${routing-key} ${u}"),
            "a b http://h:80/x"
        );
        for (raw, expected) in [
            ("http://me:${pwd}@h", "http://h"),
            ("http://${routing.key}/a@b", "http://a/a@b"),
            (
                "http://${routing.key}:1,http://me:x@b",
                "http://a:1,http://b",
            ),
            ("me:x@${routing.key}", "a"),
            (
                "http://a/${routing.key}?token=x&b=token",
                "http://a/a?token=&b=token",
            ),
            ("api_key=x&b=${routing.key}", "api_key=&b=a"),
            (
                "${spring.cloud.stream.bindings.token-out-0.destination:t}",
                "t",
            ),
        ] {
            assert_eq!(got(raw), expected);
        }
    }

    #[test]
    fn plain_and_unclosed_kept() {
        assert_eq!(expand("orders", None), "orders");
        assert_eq!(expand("a${b", None), "a${b");
    }

    #[test]
    fn self_reference_bounded() {
        let p = props(&[("a", "${a}")]);
        assert!(expand("${a}", Some(&p)).contains("${a}"));
    }

    #[test]
    fn deepest_scope_wins() {
        let mut s = PropertyScopes::default();
        s.add("p", props(&[("k", "outer")]));
        s.add("p/order/", props(&[("k", "inner")]));
        assert_eq!(s.resolve("p/order/src/A.java", "${k}"), "inner");
        assert_eq!(s.resolve("p/stock/src/A.java", "${k}"), "outer");
        assert_eq!(s.resolve("p/orderx/A.java", "${k}"), "outer");
        assert_eq!(s.resolve("q/A.java", "${k}"), "k");
    }
}
