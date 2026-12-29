//! Configured services by name, for the data points carry only as `ServiceId`.

use std::collections::{BTreeMap, BTreeSet};

use agentic_models::ServiceId;
use models::configuration::{Attribution, ServiceDescription};
use models::interaction_kind::{LOOPBACK_HOSTS, port_of};

pub struct Services<'a> {
    /// The urls of all config entries with a name.
    urls: BTreeMap<&'a str, Vec<String>>,
    /// `urls` and the addresses made from local ports, for targets with a known port only.
    port_urls: BTreeMap<&'a str, Vec<String>>,
    /// Every url, flattened, for `is_reflexive`.
    all_urls: Vec<String>,
    /// Host names beside the urls -> service, see `Attribution::hosts`.
    pub hosts: BTreeMap<String, String>,
    /// The same names as urls, for `limiting_host`.
    pub host_urls: Vec<String>,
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
            port_urls: urls.clone(),
            urls,
            all_urls: config.iter().flat_map(|sd| sd.urls.clone()).collect(),
            hosts: BTreeMap::new(),
            host_urls: vec![],
        }
    }

    pub fn attributed(config: &'a [ServiceDescription], attribution: &Attribution) -> Self {
        Self::new(config)
            .with_hosts(&attribution.hosts)
            .with_local_ports(&attribution.local_ports)
    }

    pub fn with_hosts(self, hosts: &BTreeMap<String, String>) -> Self {
        Self {
            hosts: hosts.clone(),
            host_urls: hosts.keys().map(|name| format!("http://{name}")).collect(),
            ..self
        }
    }

    /// Adds the addresses on the local host, port -> service. They change nothing for a target without a port.
    pub fn with_local_ports(mut self, ports: &BTreeMap<String, String>) -> Self {
        for (port, service) in ports {
            let Some(urls) = self.port_urls.get_mut(service.as_str()) else {
                continue;
            };
            let local = LOOPBACK_HOSTS.map(|host| format!("http://{host}:{port}"));
            urls.extend(local.clone());
            self.all_urls.extend(local);
        }
        self
    }

    /// Urls that `target` can match; none for an unassigned (`""`) or unknown service.
    pub fn urls(&self, id: &ServiceId, target: &str) -> &[String] {
        let urls = match port_of(target) {
            Some(_) => &self.port_urls,
            None => &self.urls,
        };
        urls.get(id.0.as_str()).map_or(&[], Vec::as_slice)
    }

    pub fn all_urls(&self) -> &[String] {
        &self.all_urls
    }

    /// Names of the services with a configured url that `fits`.
    pub fn with_url(&self, fits: impl Fn(&str) -> bool) -> BTreeSet<&str> {
        names(&self.urls, fits)
    }

    /// The same with the addresses made from local ports.
    pub fn with_port_url(&self, fits: impl Fn(&str) -> bool) -> BTreeSet<&str> {
        names(&self.port_urls, fits)
    }
}

fn names<'s>(
    urls: &'s BTreeMap<&str, Vec<String>>,
    fits: impl Fn(&str) -> bool,
) -> BTreeSet<&'s str> {
    let services = urls.iter();
    let services = services.filter(|(_, urls)| urls.iter().any(|url| fits(url)));
    services.map(|(name, _)| *name).collect()
}
