use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ConfigurationData {
    pub service_descriptions: Vec<ServiceDescription>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Default, Clone)]
pub struct ServiceDescription {
    pub name: String,
    pub base_dir_path: String,
    pub urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java_analysis: Option<JavaAnalysisSettings>,
}

/// Stable build-input settings; resolved paths and dependencies live in a build manifest.
#[derive(Debug, Serialize, Deserialize, ToSchema, Default, Clone)]
pub struct JavaAnalysisSettings {
    #[serde(default)]
    pub maven_profiles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts_file: Option<String>,
}

/// The service whose base directory holds `file`; `None` when no service does.
pub fn assign_service<'s>(
    file: &str,
    services: &'s [ServiceDescription],
) -> Option<&'s ServiceDescription> {
    let file = file.replace('\\', "/");
    services.iter().find(|sd| {
        let base = sd.base_dir_path.replace('\\', "/");
        file.starts_with(&base) || file.ends_with(&base) || file.contains(&format!("/{base}/"))
    })
}

/// Services that own files outside every base directory, through imports.
#[derive(Debug, Default, Clone)]
pub struct Attribution {
    /// File -> names of the services whose base-directory files import it.
    imported_by: HashMap<String, Vec<String>>,
}

impl Attribution {
    pub fn new(imported_by: HashMap<String, Vec<String>>) -> Self {
        Self { imported_by }
    }

    /// The base-directory service of `file`; else each service importing it,
    /// once per name, in configuration order.
    pub fn services_of<'s>(
        &self,
        file: &str,
        services: &'s [ServiceDescription],
    ) -> Vec<&'s ServiceDescription> {
        if let Some(sd) = assign_service(file, services) {
            return vec![sd];
        }
        let Some(names) = self.imported_by.get(file) else {
            return Vec::new();
        };
        let mut out: Vec<&ServiceDescription> = Vec::new();
        for sd in services.iter().filter(|sd| names.contains(&sd.name)) {
            if !out.iter().any(|o| o.name == sd.name) {
                out.push(sd);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svc(name: &str, base: &str) -> ServiceDescription {
        ServiceDescription {
            name: name.into(),
            base_dir_path: base.into(),
            ..Default::default()
        }
    }

    #[test]
    fn assigned_by_base_dir() {
        let services = [
            svc("app-service", "empaia/app-service"),
            svc("wbs", "empaia/workbench-service"),
        ];
        let got = assign_service("..\\empaia\\workbench-service\\wbs\\client.py", &services);
        assert_eq!(got.map(|s| s.name.as_str()), Some("wbs"));
        assert!(assign_service("../empaia/tools/x.py", &services).is_none());
    }

    #[test]
    fn base_dir_wins_then_importers_in_config_order() {
        let services = [
            svc("counter", "shop/cmd/counter"),
            svc("barista", "shop/cmd/barista"),
        ];
        let shared = "shop/pkg/pub/p.go";
        let own = "shop/cmd/counter/main.go";
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect();
        let a = Attribution::new(HashMap::from([
            (shared.to_string(), names(&["barista", "counter"])),
            (own.to_string(), names(&["barista"])),
        ]));
        let got = |f: &str| -> Vec<String> {
            a.services_of(f, &services)
                .iter()
                .map(|s| s.name.clone())
                .collect()
        };
        assert_eq!(got(shared), ["counter", "barista"]);
        assert_eq!(got(own), ["counter"]);
        assert!(got("shop/tools/x.go").is_empty());
    }
}
