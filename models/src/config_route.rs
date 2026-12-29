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
    /// `path` as the target gets it, when the adapter can tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
    #[serde(default, skip_serializing_if = "TargetHint::is_none")]
    pub hint: TargetHint,
    /// Who declared it, e.g. `zuul`, `spring-cloud-gateway`, `nginx`.
    pub framework: String,
    pub target: RouteTarget,
}

/// What can tell the target when its host is a loopback address or not known, weakest first.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum TargetHint {
    /// Nothing, e.g. for a deployed proxy, whose loopback address is its own container.
    #[default]
    None,
    /// The port; the target gets another path than the gateway, or the adapter cannot tell.
    Port,
    /// The port and the path, which the target gets unchanged.
    PortAndPath,
}

impl TargetHint {
    fn is_none(&self) -> bool {
        *self == Self::None
    }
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
