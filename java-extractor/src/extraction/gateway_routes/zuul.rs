//! Zuul `zuul.routes.<id>`: `path`, `serviceId` / `service-id`, `url`, or a plain path string.

use std::collections::BTreeMap;

use models::placeholders::{OPEN, Properties};
use models::{RouteTarget, TargetHint};

use super::Found;

const PREFIX: &str = "zuul.routes.";
const STRIPS: &[&str] = &["stripPrefix", "strip-prefix"];
const IGNORED: &[&str] = &["zuul.ignored-services", "zuul.ignoredServices"];

/// One route per route id of one file; target `serviceId`, else `url`, else the id. `all` files
/// of the module can say what is stripped.
pub fn routes(props: &Properties, all: &Properties) -> Vec<Found> {
    let mut by_id: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();
    for (key, value) in props {
        let Some(rest) = key.strip_prefix(PREFIX) else {
            continue;
        };
        let (id, field) = rest.split_once('.').unwrap_or((rest, ""));
        by_id.entry(id).or_default().insert(field, value);
    }
    by_id
        .into_iter()
        .filter_map(|(id, f)| route(id, &f, all))
        .collect()
}

fn route(id: &str, fields: &BTreeMap<&str, &str>, all: &Properties) -> Option<Found> {
    let get = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| fields.get(n))
            .map(|v| v.to_string())
    };
    let path = get(&["path", ""]);
    let target = match (get(&["serviceId", "service-id"]), get(&["url"])) {
        (Some(id), _) => RouteTarget::ServiceId(id),
        (None, Some(url)) if url.starts_with("forward:") => return None,
        (None, Some(url)) => RouteTarget::Url(url),
        (None, None) => RouteTarget::ServiceId(id.to_string()),
    };
    let of = |scope: &str| STRIPS.iter().find_map(|n| all.get(&format!("{scope}{n}")));
    let strip = get(STRIPS).or_else(|| of(&format!("{PREFIX}{id}.")).cloned());
    // Then the target also gets `zuul.prefix`.
    let keeps_prefix = all.contains_key("zuul.prefix") && of("zuul.").is_some_and(|v| v != "true");
    Some(Found {
        target_path: path
            .as_deref()
            .filter(|_| !keeps_prefix)
            .and_then(|p| target_path(p, strip.as_deref(), &target)),
        path,
        // `stripPrefix` is on by default.
        hint: TargetHint::Port,
        target,
    })
}

/// `path` without all before its first wildcard, unless `strip` is off, below the path of a URL.
fn target_path(path: &str, strip: Option<&str>, target: &RouteTarget) -> Option<String> {
    let left = match (strip, path.find("/*")) {
        (Some("false"), _) | (None | Some("true"), None) => path,
        (None | Some("true"), Some(at)) => &path[at..],
        _ => return None,
    };
    let base = match target {
        RouteTarget::Url(url) if url.contains(OPEN) => return None,
        RouteTarget::Url(url) => url.split_once("://")?.1.split_once('/'),
        _ => None,
    };
    let base = base.map_or("", |(_, base)| base.trim_matches('/'));
    let path = [base, left.trim_start_matches('/')];
    Some(format!("/{}", path.join("/").trim_start_matches('/')))
}

/// Whether implicit discovery routes are switched off (`ignored-services: '*'`).
pub fn ignores_all(props: &Properties) -> bool {
    IGNORED.iter().filter_map(|k| props.get(*k)).any(|v| {
        v.split(',')
            .any(|s| s.trim().trim_matches(['\'', '"']) == "*")
    })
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
    fn service_id_url_and_plain() {
        let p = props(&[
            ("zuul.routes.orders.path", "/orders/**"),
            ("zuul.routes.orders.serviceId", "order"),
            ("zuul.routes.auth.path", "/uaa/**"),
            ("zuul.routes.auth.url", "http://auth-service:5000"),
            ("zuul.routes.catalog", "/catalog/**"),
            ("zuul.routes.home.url", "forward:/home"),
        ]);
        let got: Vec<_> = routes(&p, &p)
            .into_iter()
            .map(|r| (r.path, r.target))
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    Some("/uaa/**".into()),
                    RouteTarget::Url("http://auth-service:5000".into())
                ),
                (
                    Some("/catalog/**".into()),
                    RouteTarget::ServiceId("catalog".into())
                ),
                (
                    Some("/orders/**".into()),
                    RouteTarget::ServiceId("order".into())
                ),
            ]
        );
    }

    #[test]
    fn path_that_the_target_gets() {
        for (extra, want) in [
            (&[][..], Some("/**")),
            (&[("zuul.routes.a.stripPrefix", "false")], Some("/a/b/**")),
            (&[("zuul.routes.a.strip-prefix", "${S}")], None),
            (
                &[("zuul.routes.a.url", "http://a:80/base/")],
                Some("/base/**"),
            ),
            (&[("zuul.routes.a.url", "http://a:80")], Some("/**")),
            (&[("zuul.routes.a.url", "${A_URL}")], None),
            (&[("zuul.routes.a.url", "http://a:80${BASE}")], None),
            (&[("zuul.prefix", "/api")], Some("/**")),
            (
                &[("zuul.prefix", "/api"), ("zuul.stripPrefix", "false")],
                None,
            ),
        ] {
            let mut p = props(extra);
            p.insert("zuul.routes.a.path".into(), "/a/b/**".into());
            assert_eq!(routes(&p, &p)[0].target_path.as_deref(), want, "{extra:?}");
        }
        let literal = props(&[("zuul.routes.a.path", "/a/b")]);
        assert_eq!(
            routes(&literal, &literal)[0].target_path.as_deref(),
            Some("/a/b")
        );
        let elsewhere = props(&[
            ("zuul.routes.a.path", "a/**"),
            ("zuul.routes.a.stripPrefix", "false"),
        ]);
        let own = props(&[("zuul.routes.a.path", "a/**")]);
        let got = routes(&own, &elsewhere);
        assert_eq!(got[0].target_path.as_deref(), Some("/a/**"));
        let pathless = props(&[("zuul.routes.a.serviceId", "b")]);
        assert_eq!(routes(&pathless, &pathless)[0].target_path, None);
    }

    #[test]
    fn ignored_services_star() {
        assert!(ignores_all(&props(&[("zuul.ignoredServices", "'*'")])));
        assert!(ignores_all(&props(&[("zuul.ignored-services", "*")])));
        assert!(!ignores_all(&props(&[("zuul.ignored-services", "admin")])));
    }
}
