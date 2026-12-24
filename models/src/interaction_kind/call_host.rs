//! What the host of a call says about the services the call can reach.

use super::host_of;

/// Endings of public names. Country codes are recognised by their length. Newer endings
/// (`dev`, `app`) are left out, because clusters use such words as namespaces.
const PUBLIC_ENDINGS: &[&str] = &["com", "org", "net", "edu", "gov", "mil"];

/// The host that a call is limited to: a host in `all_urls`, also when written as a cluster
/// name (`beta.ns`, `beta.ns.svc`, `beta.ns.svc.cluster.local`), or a public host that nobody
/// in `all_urls` has. `None` if the host is missing, partly unknown, or can be another name
/// of a service; then only the path can tell.
pub fn limiting_host(target_uri: &str, all_urls: &[String]) -> Option<String> {
    let written = host_of(target_uri).trim_end_matches('.');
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
    // Code writes DNS names in lower case; `c.CartService` is an expression without a value.
    if written.contains(|c: char| c == '{' || c.is_ascii_uppercase()) {
        return None;
    }
    let labels: Vec<&str> = host.split('.').collect();
    match labels[..] {
        [service, _, "svc", ..] => known(service).then(|| service.to_string()),
        _ if is_public(&labels) => Some(host),
        [service, _] => known(service).then(|| service.to_string()),
        _ => None,
    }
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
        limiting_host(&format!("http://{host}/items"), &urls)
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
        for host in ["example.com", "beta.example.com", "beta.com", "a.co.uk"] {
            assert_eq!(limit(host).as_deref(), Some(host));
        }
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
            "beta.{ns}",
            "{env}.example.com",
        ] {
            assert_eq!(limit(host), None, "{host}");
        }
        assert_eq!(limiting_host("/items", &["http://beta".into()]), None);
    }
}
