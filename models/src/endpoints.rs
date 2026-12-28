use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{HttpMethod, Parameter};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema, Clone, Default)]
pub struct Endpoint {
    pub function_name: String,
    pub function_hash: String,
    pub http_method: HttpMethod,
    pub parameters: Vec<Parameter>,
    pub uri: String,
    pub file_path: String,
    pub router_variable: Option<String>,
    /// Function containing the route registration, `None` at module level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enclosing_function: Option<String>,
    /// Dotted path of the type declaring an annotated handler (`Outer.Inner`): its router
    /// in route facts. Never serialized.
    #[serde(skip)]
    pub declaring_type: Option<String>,
    /// Source text of a `uri` that is not one plain literal, evaluated in pass 3. Never serialized.
    #[serde(skip)]
    pub uri_expr: Option<String>,
    /// Unevaluated prefix chains, outermost first: pass 2 -> pass 3 only, never serialized.
    #[serde(skip)]
    pub route_prefixes: Vec<Vec<PrefixExpr>>,
    /// Paths of the applications that serve it, like `/rest`, each in front of one of its URIs.
    /// Never serialized.
    #[serde(skip)]
    pub application_paths: Vec<String>,
    /// `uri` without the path of its application: a proxy or a base url can add that. Never
    /// serialized.
    #[serde(skip)]
    pub bare_uri: Option<String>,
}

/// Part of a path, like the prefix of a router, and the file where it is written.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone)]
pub struct PrefixExpr {
    pub file_path: String,
    pub expr: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_prefixes_not_serialized() {
        let endpoint = Endpoint {
            uri: "/x".to_string(),
            route_prefixes: vec![vec![PrefixExpr {
                file_path: "a.py".to_string(),
                expr: "BASE".to_string(),
            }]],
            ..Default::default()
        };
        let json = serde_json::to_value(&endpoint).expect("endpoint serializes");
        assert!(json.get("route_prefixes").is_none());
        let back: Endpoint = serde_json::from_value(json).expect("endpoint deserializes");
        assert!(back.route_prefixes.is_empty());
        assert_eq!(back.uri, "/x");
    }
}
