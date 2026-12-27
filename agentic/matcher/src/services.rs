//! Configured services by name, for the data points carry only as `ServiceId`.

use std::collections::{BTreeMap, BTreeSet};

use agentic_models::ServiceId;
use models::configuration::ServiceDescription;

pub struct Services<'a> {
    /// The urls of all config entries with a name.
    urls: BTreeMap<&'a str, Vec<String>>,
    /// Every configured url, flattened, for `is_reflexive`.
    all_urls: Vec<String>,
    /// Host names in no url -> service, see `Attribution::hosts`.
    hosts: BTreeMap<String, String>,
    /// The same names as urls, for `limiting_host`.
    host_urls: Vec<String>,
}

impl<'a> Services<'a> {
    pub fn new(config: &'a [ServiceDescription]) -> Self {
        let mut urls: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for sd in config {
            urls.entry(sd.name.as_str())
                .or_default()
                .extend(sd.urls.clone());
        }
        Self {
            urls,
            all_urls: config.iter().flat_map(|sd| sd.urls.clone()).collect(),
            hosts: BTreeMap::new(),
            host_urls: vec![],
        }
    }

    pub fn with_hosts(self, hosts: &BTreeMap<String, String>) -> Self {
        Self {
            hosts: hosts.clone(),
            host_urls: hosts.keys().map(|name| format!("http://{name}")).collect(),
            ..self
        }
    }

    /// Configured urls; none for an unassigned (`""`) or unknown service.
    pub fn urls(&self, id: &ServiceId) -> &[String] {
        self.urls.get(id.0.as_str()).map_or(&[], Vec::as_slice)
    }

    pub fn all_urls(&self) -> &[String] {
        &self.all_urls
    }

    pub fn host_urls(&self) -> &[String] {
        &self.host_urls
    }

    pub fn of_host(&self, name: &str) -> Option<&str> {
        self.hosts.get(name).map(String::as_str)
    }

    /// Names of the services with a url that `fits`.
    pub fn with_url(&self, fits: impl Fn(&str) -> bool) -> BTreeSet<&str> {
        let services = self.urls.iter();
        let services = services.filter(|(_, urls)| urls.iter().any(|url| fits(url)));
        services.map(|(name, _)| *name).collect()
    }
}
