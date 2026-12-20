//! Gateway and proxy routes declared in configuration. Language-neutral:
//! framework adapters produce them, one resolver turns them into links.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ConfigRoute {
    /// The file that declares the route.
    pub file_path: String,
    /// Module the route belongs to when that is not the file's own module,
    /// e.g. a config-server shared file merged into a gateway's scope.
    pub owner_root: Option<String>,
    /// Path pattern, e.g. `/orders/**`, when the route has one.
    pub path: Option<String>,
    /// Who declared it, e.g. `zuul`, `spring-cloud-gateway`, `nginx`.
    pub framework: String,
    pub target: RouteTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RouteTarget {
    /// A discovery-registered service name.
    ServiceId(String),
    Url(String),
    /// Every service the discovery server knows (implicit routes).
    Discovered,
}

impl std::fmt::Display for RouteTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ServiceId(id) => write!(f, "{id}"),
            Self::Url(url) => write!(f, "{url}"),
            Self::Discovered => write!(f, "*"),
        }
    }
}
