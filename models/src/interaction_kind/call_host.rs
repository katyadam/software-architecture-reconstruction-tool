//! What the host of a call says about the services the call can reach.

use super::{classify::written_host, host_of};
use crate::ir::language::Language;

/// Endings of public names. Country codes are recognised by their length. Newer endings
/// (`dev`, `app`) are left out, because clusters use such words as namespaces.
const PUBLIC_ENDINGS: &[&str] = &["com", "org", "net", "edu", "gov", "mil"];

/// The host that a call is limited to: a host in `all_urls`, also when written as a cluster
/// name (`beta.ns`, `beta.ns.svc`, `beta.ns.svc.cluster.local`), or a public host that nobody
/// in `all_urls` has. `None` if the host is missing, partly unknown, or can be another name
/// of a service; then only the path can tell. `caller_file` gives the language of the call: for Go
/// only a host with a dot at its end is known to hold no name without a value.
pub fn limiting_host(target_uri: &str, caller_file: &str, all_urls: &[String]) -> Option<String> {
    let written = host_of(target_uri);
    let host = written.to_ascii_lowercase();
    let known = |name: &str| {
        !name.is_empty()
            && all_urls
                .iter()
                .any(|url| host_of(url).eq_ignore_ascii_case(name))
    };
    if known(&host) {
        return Some(host);
    }
    // Code writes DNS names in lower case; `c.CartService`, `pick(env).example.com` and
    // `{env}.example.com` hold an expression without a value.
    let is_name =
        |c: char| c.is_alphanumeric() && !c.is_uppercase() || matches!(c, '-' | '_' | '.');
    if !written.chars().all(is_name) {
        return None;
    }
    let is_literal = Language::from_path(caller_file).marks_unknown_names()
        || written_host(target_uri).ends_with('.');
    let labels: Vec<&str> = host.split('.').collect();
    match labels[..] {
        [service, _, "svc", ..] => known(service).then(|| service.to_string()),
        _ if !is_literal => None,
        _ if is_public(&labels) => Some(host),
        [service, _] => known(service).then(|| service.to_string()),
        _ => None,
    }
}

/// Whether the host of a call is one of `pulled`: services that the deployment runs from images of
/// others. They are none of the configured services. `caller_file` as for [`limiting_host`].
pub fn is_pulled(target_uri: &str, caller_file: &str, pulled: &[String]) -> bool {
    let host = host_of(target_uri);
    Language::from_path(caller_file).marks_unknown_names()
        && pulled.iter().any(|name| name.eq_ignore_ascii_case(host))
}

/// `example.com`, `api.example.io`; not `billing.qa`, which can be a service in a namespace.
fn is_public(labels: &[&str]) -> bool {
    let Some((ending, names)) = labels.split_last() else {
        return false;
    };
    let is_country = ending.len() == 2 && ending.bytes().all(|b| b.is_ascii_alphabetic());
    !names.is_empty() && PUBLIC_ENDINGS.contains(ending) || names.len() >= 2 && is_country
}

#[cfg(test)]
mod tests {
    use super::limiting_host;

    fn limit(host: &str) -> Option<String> {
        let urls = ["http://beta:8080", "https://shop.example.com"].map(String::from);
        limiting_host(&format!("http://{host}/items"), "a.py", &urls)
    }

    #[test]
    fn go_host_can_hold_a_name_without_a_value() {
        let urls = ["http://beta:8080".to_string()];
        let limit = |host: &str| limiting_host(&format!("http://{host}/items"), "a.go", &urls);
        for host in ["env.example.com", "node.net", "beta.addr"] {
            assert_eq!(limit(host), None, "{host}");
        }
        for host in ["beta:80", "beta.shop.svc.cluster.local"] {
            assert_eq!(limit(host).as_deref(), Some("beta"), "{host}");
        }
        // Go extraction marks a literal host with a dot.
        for (host, service) in [
            ("api.example.com.", "api.example.com"),
            ("api.example.com.:env", "api.example.com"),
            ("beta.shop.:80", "beta"),
        ] {
            assert_eq!(limit(host).as_deref(), Some(service), "{host}");
        }
        assert_eq!(limit("alias.shop."), None);
    }

    #[test]
    fn configured_host_in_every_form() {
        for host in [
            "beta",
            "BETA:9090",
            "beta.shop",
            "beta.qa",
            "beta.shop.svc",
            "beta.shop.svc.cluster.local.:80",
            "beta.shop.svc.k8s.example.com",
        ] {
            assert_eq!(limit(host).as_deref(), Some("beta"), "{host}");
        }
        assert_eq!(limit("shop.example.com"), Some("shop.example.com".into()));
    }

    #[test]
    fn public_host_is_never_a_service() {
        for host in [
            "example.com",
            "bücher.example.com",
            "beta.example.com",
            "beta.com",
            "a.co.uk",
        ] {
            assert_eq!(limit(host).as_deref(), Some(host));
        }
    }

    #[test]
    fn pulled_host() {
        let is_pulled = |uri: &str, file: &str| super::is_pulled(uri, file, &["store".into()]);
        assert!(is_pulled("http://Store:80/items", "A.java"));
        // Can be a variable.
        assert!(!is_pulled("http://store/items", "a.go"));
        assert!(!is_pulled("http://{store}/items", "a.py"));
        assert!(!is_pulled("http://store.shop/items", "a.py"));
    }

    #[test]
    fn host_that_can_be_another_name() {
        for host in [
            "",
            "alias",
            "test-beta",
            "beta2.shop",
            "alias.qa",
            "alias.shop.svc.cluster.local",
            "10.0.0.5:80",
            "[::1]:80",
            "beta.shop.internal",
            "{host}",
            "beta.CartService",
            "s.cfg.DB",
            "pick(env).example.com",
            "\"env\".example.com",
            "%s.example.com",
            "beta.{ns}",
            "{env}.example.com",
        ] {
            assert_eq!(limit(host), None, "{host}");
        }
        assert_eq!(
            limiting_host("/items", "a.py", &["http://beta".into()]),
            None
        );
    }
}
