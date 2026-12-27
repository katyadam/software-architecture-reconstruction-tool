//! `env-scraper` — pure business logic for discovering and parsing environment
//! variable definitions from `.env*` and `docker-compose*.{yml,yaml}` files,
//! and which of them a source file reads, Kubernetes manifests included.

pub mod discovery;
mod host_names;
pub mod kubernetes;
pub mod merge;
pub mod parsers;
mod pulled_services;
pub mod routes;
pub mod scoped;

pub use pulled_services::pulled_hosts;
pub use scoped::ScopedEnv;

use std::collections::HashMap;
use std::path::Path;

/// Scrape all env vars from `.env*` and `docker-compose*.{yml,yaml}` files
/// found under `root`. Returns a merged flat map of KEY -> value.
pub fn scrape(root: &Path) -> HashMap<String, String> {
    merge::merge(entries(root))
        .entries
        .into_iter()
        .map(|e| (e.name, e.value))
        .collect()
}

/// Every entry found under `root`, in discovery order.
fn entries(root: &Path) -> Vec<parsers::EnvEntry> {
    let discovered = discovery::discover(
        root,
        &[
            parsers::SourceKind::DotEnv,
            parsers::SourceKind::DockerCompose,
        ],
        discovery::DEFAULT_MAX_DEPTH,
    );
    parsers::parse_all(&discovered)
}
