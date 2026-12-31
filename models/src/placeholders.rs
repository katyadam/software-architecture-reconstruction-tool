//! `${key}` and `${key:default}` placeholders, resolved per module scope.
//! Language-neutral: adapters supply the scopes, nothing here knows a framework.

mod secrets;

use std::collections::{BTreeMap, BTreeSet};

pub use secrets::{names_secret, without_secrets};

/// Property key -> value.
pub type Properties = BTreeMap<String, String>;

/// Start of a placeholder.
pub const OPEN: &str = "${";
/// Bounds nested and self-referencing placeholders.
const MAX_DEPTH: usize = 8;
/// Most bytes of values that are read for one text: a value can name others many times.
const MAX_READ: usize = 100_000;

/// Property scopes by module root; a file belongs to the deepest root above it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PropertyScopes {
    scopes: Vec<(String, Properties)>,
    /// Ports of the local host that tell a service.
    pub local_ports: BTreeSet<String>,
    /// Module root -> the roots of the modules that it depends on, directly or not, and its own.
    pub uses: BTreeMap<String, BTreeSet<String>>,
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

    /// Module roots with their properties.
    pub fn iter(&self) -> impl Iterator<Item = &(String, Properties)> {
        self.scopes.iter()
    }

    /// The deepest scope with properties whose root contains `file`.
    pub fn scope(&self, file: &str) -> Option<&Properties> {
        self.deepest(file, |properties| !properties.is_empty())
    }

    /// The scope of the module of `file`, also if it is empty: what a module says about itself
    /// does not hold for one inside it.
    pub fn own_scope(&self, file: &str) -> Option<&Properties> {
        self.deepest(file, |_| true)
    }

    fn deepest(&self, file: &str, is_wanted: fn(&Properties) -> bool) -> Option<&Properties> {
        let file = normalize(file);
        self.scopes
            .iter()
            .filter(|(root, properties)| {
                file.strip_prefix(root.as_str())
                    .is_some_and(|rest| rest.starts_with('/') && is_wanted(properties))
            })
            // A Maven and a Gradle build can share a root.
            .max_by_key(|(root, properties)| (root.len(), !properties.is_empty()))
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
    /// Bytes of values read so far, and one for each placeholder.
    read: usize,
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
pub fn closing(body: &str) -> Option<usize> {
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
        ..*missing
    };
    let key = expand_at(key, properties, depth + 1, &mut unknown_key);
    let value = properties.and_then(|p| p.get(key.trim()));
    missing.read = unknown_key.read + value.map_or(0, String::len) + 1;
    if missing.read > MAX_READ {
        missing.any = true;
        // Without its default, which can be that of a secret.
        return format!("{OPEN}{}}}", key.trim());
    }
    let is_secret = names_secret(&key);
    let default = default.filter(|_| !is_secret);
    match value {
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
    fn values_that_multiply_are_bounded() {
        let mut p = props(&[("ok", "x"), ("k0", "a"), ("which", "db.password")]);
        p.insert("big0".to_string(), "b".repeat(9_000));
        for i in 0..9 {
            p.insert(format!("k{}", i + 1), format!("${{k{i}}}").repeat(9));
            p.insert(format!("n{}", i + 1), format!("${{${{n{i}}}}}").repeat(9));
            p.insert(format!("big{}", i + 1), format!("${{big{i}}}").repeat(99));
        }
        for last in ["${k9}", "${n9}", "${big2}", "${none:${k9}}"] {
            let text = expand_known(&format!("{last}${{${{which}}:S3CRET}}"), Some(&p));
            assert!(text.len() < 1_000_000, "{last}: {}", text.len());
            assert!(text.contains(OPEN) && !text.contains("S3CRET"), "{last}");
        }
        let known = format!("x/{}", "a".repeat(81));
        assert_eq!(expand_known("${ok}/${k2}", Some(&p)), known);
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
