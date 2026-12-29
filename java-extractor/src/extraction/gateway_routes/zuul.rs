//! Zuul `zuul.routes.<id>`: `path`, `serviceId` / `service-id`, `url`, or a plain path string.

use std::collections::BTreeMap;

use models::placeholders::Properties;
use models::{RouteTarget, TargetHint};

use super::Found;

const PREFIX: &str = "zuul.routes.";
const STRIPS: &[&str] = &["zuul.strip-prefix", "zuul.stripPrefix"];
const IGNORED: &[&str] = &["zuul.ignored-services", "zuul.ignoredServices"];

/// One route per route id; target `serviceId`, else `url`, else the id.
pub fn routes(props: &Properties) -> Vec<Found> {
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
        .filter_map(|(id, f)| route(id, &f))
        .map(|mut r| {
            // Then the target also gets `zuul.prefix`.
            let mut strips = STRIPS.iter().filter_map(|k| props.get(*k));
            if props.contains_key("zuul.prefix") && strips.any(|v| v != "true") {
                r.target_path = None;
            }
            r
        })
        .collect()
}

fn route(id: &str, fields: &BTreeMap<&str, &str>) -> Option<Found> {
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
    let strip = get(&["stripPrefix", "strip-prefix"]);
    Some(Found {
        target_path: path
            .as_deref()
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
        RouteTarget::Url(url) => url.split_once("://")?.1.split_once('/'),
        _ => None,
    };
    let base = base.map(|(_, base)| base.trim_end_matches('/'));
    let base = base.filter(|base| !base.is_empty());
    Some(base.map_or(left.to_string(), |base| format!("/{base}{left}")))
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
        let got: Vec<_> = routes(&p).into_iter().map(|r| (r.path, r.target)).collect();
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
            (&[("zuul.prefix", "/api")], Some("/**")),
            (
                &[("zuul.prefix", "/api"), ("zuul.stripPrefix", "false")],
                None,
            ),
        ] {
            let mut p = props(extra);
            p.insert("zuul.routes.a.path".into(), "/a/b/**".into());
            assert_eq!(routes(&p)[0].target_path.as_deref(), want, "{extra:?}");
        }
        let literal = props(&[("zuul.routes.a.path", "/a/b")]);
        assert_eq!(routes(&literal)[0].target_path.as_deref(), Some("/a/b"));
        let pathless = props(&[("zuul.routes.a.serviceId", "b")]);
        assert_eq!(routes(&pathless)[0].target_path, None);
    }

    #[test]
    fn ignored_services_star() {
        assert!(ignores_all(&props(&[("zuul.ignoredServices", "'*'")])));
        assert!(ignores_all(&props(&[("zuul.ignored-services", "*")])));
        assert!(!ignores_all(&props(&[("zuul.ignored-services", "admin")])));
    }
}
