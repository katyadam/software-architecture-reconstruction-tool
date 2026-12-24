//! Spring Cloud Gateway `spring.cloud.gateway[.server.<stack>].routes[n]`:
//! `uri` (`lb://<name>` or a URL) and the first `Path=` predicate.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use models::placeholders::Properties;
use models::{RouteTarget, TargetHint};
use regex::Regex;

use super::Found;

const LOAD_BALANCED: &str = "lb://";
const GATEWAY: &str = "spring.cloud.gateway";
const DEFAULT_FILTERS: &[&str] = &[".default-filters", ".defaultFilters"];
/// Filters that change the path of the request.
const REWRITES: &[&str] = &["StripPrefix", "PrefixPath", "SetPath", "RewritePath"];
/// Filters that make the `uri` meaningless: `SetRequestUri`, `RequestHeaderToRequestUri`.
const REDIRECTS: &[&str] = &["RequestUri", "RedirectTo"];

fn route_key() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^spring\.cloud\.gateway(?:\.server\.[A-Za-z-]+)?\.routes\[(\d+)\]\.(.+)$").ok()
    })
    .as_ref()
}

/// One route per route index with a `uri`, in index order.
pub fn routes(props: &Properties) -> Vec<Found> {
    let Some(re) = route_key() else {
        return vec![];
    };
    let mut by_index: BTreeMap<(String, usize), Vec<(&str, &str)>> = BTreeMap::new();
    for (key, value) in props {
        let Some(c) = re.captures(key) else { continue };
        let (Some(i), Some(field)) = (c.get(1), c.get(2)) else {
            continue;
        };
        let prefix = key[..i.start()].to_string();
        let index = i.as_str().parse().unwrap_or(usize::MAX);
        by_index
            .entry((prefix, index))
            .or_default()
            .push((&key[field.start()..], value));
    }
    by_index.into_values().filter_map(|f| route(&f)).collect()
}

fn route(fields: &[(&str, &str)]) -> Option<Found> {
    let uri = fields.iter().find(|(f, _)| *f == "uri")?.1;
    let target = match uri.strip_prefix(LOAD_BALANCED) {
        Some(name) => RouteTarget::ServiceId(name.trim_end_matches('/').to_string()),
        None => RouteTarget::Url(uri.to_string()),
    };
    let filters = fields.iter().filter(|(f, _)| f.starts_with("filters"));
    Some(Found {
        path: path(fields),
        hint: hint(filters.map(|(_, value)| *value)),
        target,
    })
}

/// The most that the default filters leave to every route.
pub fn default_hint(props: &Properties) -> TargetHint {
    let filters = props
        .iter()
        .filter(|(key, _)| key.starts_with(GATEWAY))
        .filter(|(key, _)| DEFAULT_FILTERS.iter().any(|f| key.contains(f)))
        .map(|(_, value)| value.as_str());
    hint(filters)
}

/// By the filter names, as in `StripPrefix=1`, or alone in the long form.
fn hint<'a>(filters: impl Iterator<Item = &'a str>) -> TargetHint {
    let of_one = |filter: &str| {
        let is_any = |names: &[&str]| names.iter().any(|name| filter.contains(name));
        if is_any(REDIRECTS) {
            TargetHint::None
        } else if is_any(REWRITES) {
            TargetHint::Port
        } else {
            TargetHint::PortAndPath
        }
    };
    filters.map(of_one).min().unwrap_or(TargetHint::PortAndPath)
}

/// `predicates[n]: Path=/a/**,/b/**` or `predicates[n].args.pattern(s)`.
fn path(fields: &[(&str, &str)]) -> Option<String> {
    let mut preds: Vec<&(&str, &str)> = fields
        .iter()
        .filter(|(f, _)| f.starts_with("predicates["))
        .collect();
    preds.sort_by_key(|(f, _)| (index(f), *f));
    preds.into_iter().find_map(|(field, value)| {
        let short = value.strip_prefix("Path=").filter(|_| !field.contains('.'));
        let long = field
            .contains(".args.")
            .then_some(*value)
            .filter(|v| v.starts_with('/'));
        short
            .or(long)
            .and_then(|v| v.split(',').next())
            .map(|v| v.trim().to_string())
    })
}

/// `n` of `predicates[n]...`, so `[10]` sorts after `[2]`.
fn index(field: &str) -> usize {
    field
        .trim_start_matches("predicates[")
        .split(']')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(usize::MAX)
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

    fn found(path: Option<&str>, target: RouteTarget) -> Found {
        Found {
            path: path.map(str::to_string),
            hint: TargetHint::PortAndPath,
            target,
        }
    }

    #[test]
    fn filters_that_change_the_path() {
        for (key, value, want) in [
            ("filters[0]", "TokenRelay", TargetHint::PortAndPath),
            ("filters[1]", "StripPrefix=1", TargetHint::Port),
            (
                "filters[0]",
                "RewritePath=/a/(?<x>.*), /$\\{x}",
                TargetHint::Port,
            ),
            (
                "filters[0]",
                "RedirectTo=302, https://a.com",
                TargetHint::None,
            ),
            ("filters[0].name", "SetPath", TargetHint::Port),
            (
                "filters[0]",
                "RequestHeaderToRequestUri=X-To",
                TargetHint::None,
            ),
        ] {
            let p = props(&[
                ("spring.cloud.gateway.routes[0].uri", "lb://a"),
                (&format!("spring.cloud.gateway.routes[0].{key}"), value),
            ]);
            assert_eq!(routes(&p)[0].hint, want, "{value}");
        }
    }

    #[test]
    fn load_balanced_and_url() {
        let p = props(&[
            ("spring.cloud.gateway.routes[0].id", "customers"),
            (
                "spring.cloud.gateway.routes[0].uri",
                "lb://customers-service",
            ),
            (
                "spring.cloud.gateway.routes[0].predicates[0]",
                "Path=/api/customer/**",
            ),
            ("spring.cloud.gateway.routes[1].uri", "${customer.url}"),
            ("spring.cloud.gateway.routes[1].predicates[0].name", "Path"),
            (
                "spring.cloud.gateway.routes[1].predicates[0].args.pattern",
                "/customers/**",
            ),
        ]);
        assert_eq!(
            routes(&p),
            vec![
                found(
                    Some("/api/customer/**"),
                    RouteTarget::ServiceId("customers-service".into())
                ),
                found(
                    Some("/customers/**"),
                    RouteTarget::Url("${customer.url}".into())
                ),
            ]
        );
    }

    #[test]
    fn server_webflux_prefix() {
        let p = props(&[(
            "spring.cloud.gateway.server.webflux.routes[0].uri",
            "lb://flight",
        )]);
        assert_eq!(
            routes(&p),
            vec![found(None, RouteTarget::ServiceId("flight".into()))]
        );
    }

    #[test]
    fn predicates_in_numeric_order() {
        let p = props(&[
            ("spring.cloud.gateway.routes[0].uri", "lb://a"),
            (
                "spring.cloud.gateway.routes[0].predicates[10]",
                "Path=/late/**",
            ),
            (
                "spring.cloud.gateway.routes[0].predicates[2]",
                "Path=/first/**",
            ),
        ]);
        assert_eq!(routes(&p)[0].path.as_deref(), Some("/first/**"));
    }
}
