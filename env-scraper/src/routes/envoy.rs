//! Envoy routes: every `route.cluster` used by a route, resolved to the
//! cluster's first `socket_address`.

use std::collections::BTreeMap;

use models::{ConfigRoute, RouteTarget, TargetHint};
use serde_yaml::Value;

const FRAMEWORK: &str = "envoy";

/// One route per route entry whose cluster has a socket address.
pub fn routes(path: &str, text: &str) -> Vec<ConfigRoute> {
    let Ok(doc) = serde_yaml::from_str::<Value>(&quote_placeholders(text)) else {
        return vec![];
    };
    let addresses = cluster_addresses(&doc);
    let mut used = Vec::new();
    route_clusters(&doc, &mut used);
    used.into_iter()
        .filter_map(|(prefix, cluster)| {
            Some(ConfigRoute {
                file_path: path.to_string(),
                owner_root: None,
                path: prefix,
                target_path: None,
                hint: TargetHint::None,
                framework: FRAMEWORK.to_string(),
                target: RouteTarget::Url(addresses.get(&cluster)?.clone()),
            })
        })
        .collect()
}

/// Templates leave `${VAR}` bare, which breaks YAML flow maps: quote each
/// bare `: ${VAR}` value.
fn quote_placeholders(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(": ${") {
        let Some(len) = rest[at..].find('}') else {
            break;
        };
        let end = at + len + 1;
        out.push_str(&rest[..at + 2]);
        out.push('"');
        out.push_str(&rest[at + 2..end]);
        out.push('"');
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Whether `text` looks like an Envoy bootstrap config.
pub fn is_envoy(text: &str) -> bool {
    text.contains("static_resources") && text.contains("clusters")
}

/// `(match.prefix, route.cluster)` for every route entry, in document order.
fn route_clusters(v: &Value, out: &mut Vec<(Option<String>, String)>) {
    match v {
        Value::Mapping(m) => {
            let cluster = m
                .get("route")
                .and_then(|r| r.get("cluster"))
                .and_then(Value::as_str);
            if let Some(cluster) = cluster {
                let prefix = m
                    .get("match")
                    .and_then(|x| x.get("prefix"))
                    .and_then(Value::as_str);
                out.push((prefix.map(str::to_string), cluster.to_string()));
            }
            m.values().for_each(|x| route_clusters(x, out));
        }
        Value::Sequence(s) => s.iter().for_each(|x| route_clusters(x, out)),
        _ => {}
    }
}

/// Cluster name -> `http://<address>:<port>` of its first socket address.
fn cluster_addresses(doc: &Value) -> BTreeMap<String, String> {
    let clusters = doc
        .get("static_resources")
        .and_then(|s| s.get("clusters"))
        .and_then(Value::as_sequence);
    let mut out = BTreeMap::new();
    for c in clusters.into_iter().flatten() {
        let (Some(name), Some(addr)) = (c.get("name").and_then(Value::as_str), first_socket(c))
        else {
            continue;
        };
        out.insert(name.to_string(), addr);
    }
    out
}

fn first_socket(v: &Value) -> Option<String> {
    match v {
        Value::Mapping(m) => {
            if let Some(s) = m.get("socket_address") {
                let host = scalar(s.get("address")?)?;
                return Some(match s.get("port_value").and_then(scalar) {
                    Some(port) => format!("http://{host}:{port}"),
                    None => format!("http://{host}"),
                });
            }
            m.values().find_map(first_socket)
        }
        Value::Sequence(s) => s.iter().find_map(first_socket),
        _ => None,
    }
}

fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML: &str = r#"
static_resources:
  listeners:
    - address:
        socket_address: { address: "${ENVOY_ADDR}", port_value: ${ENVOY_PORT} }
      filter_chains:
        - filters:
            - typed_config:
                route_config:
                  virtual_hosts:
                    - routes:
                        - match: { prefix: "/images/" }
                          route: { cluster: image-provider, prefix_rewrite: "/" }
                        - match: { prefix: "/" }
                          route: { cluster: frontend }
  clusters:
    - name: frontend
      load_assignment:
        endpoints:
          - lb_endpoints:
              - endpoint:
                  address:
                    socket_address:
                      address: ${FRONTEND_HOST}
                      port_value: ${FRONTEND_PORT}
"#;

    #[test]
    fn routes_with_known_clusters() {
        assert!(is_envoy(YAML));
        let got = routes("envoy.tmpl.yaml", YAML);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].path.as_deref(), Some("/"));
        assert_eq!(
            got[0].target,
            RouteTarget::Url("http://${FRONTEND_HOST}:${FRONTEND_PORT}".into())
        );
    }
}
