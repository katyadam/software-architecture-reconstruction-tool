//! Configured services by name, for the data points carry only as `ServiceId`.

use std::collections::BTreeMap;

use agentic_models::ServiceId;
use models::configuration::ServiceDescription;

pub struct Services<'a> {
    /// The urls of all config entries with a name.
    urls: BTreeMap<&'a str, Vec<String>>,
    /// Every configured url, flattened, for `is_reflexive`.
    all_urls: Vec<String>,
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
        }
    }

    /// Configured urls; none for an unassigned (`""`) or unknown service.
    pub fn urls(&self, id: &ServiceId) -> &[String] {
        self.urls.get(id.0.as_str()).map_or(&[], Vec::as_slice)
    }

    pub fn all_urls(&self) -> &[String] {
        &self.all_urls
    }
}
