use std::cmp::Reverse;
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

/// Where a base directory lies in the path of a file it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BaseMatch {
    depth: usize,
    /// Byte offsets of the base directory in the path.
    pub start: usize,
    pub end: usize,
}

impl BaseMatch {
    /// The highest rank owns the file: the deepest base, then the one nearest the path's start.
    pub fn rank(&self) -> (usize, Reverse<usize>) {
        (self.depth, Reverse(self.end))
    }
}

/// `base` in `file` by whole path components. The base may be a fragment of the path, unless
/// both name the same start: `/x`, or `./x` for a file `./..`. `.` and the empty base hold
/// every file.
pub fn base_match(base: &str, file: &str) -> Option<BaseMatch> {
    let wanted = components(base);
    let depth = wanted.len();
    if depth == 0 {
        return Some(BaseMatch {
            depth,
            start: 0,
            end: 0,
        });
    }
    let dirs = components(file);
    let same = |w: &[(usize, &str)]| w.iter().zip(&wanted).all(|(d, b)| d.1 == b.1);
    let from_here = |path: &str| path.split(['/', '\\']).next() == Some(".");
    let rooted = base.starts_with(['/', '\\']) || (from_here(base) && from_here(file));
    let at = dirs.windows(depth).position(same)?;
    if rooted && at > 0 {
        return None;
    }
    let (last, name) = dirs[at + depth - 1];
    Some(BaseMatch {
        depth,
        start: if rooted { 0 } else { dirs[at].0 },
        end: last + name.len(),
    })
}

/// Path components with their byte offsets, without empty ones and `.`.
fn components(path: &str) -> Vec<(usize, &str)> {
    let mut next = 0;
    path.split(['/', '\\'])
        .map(|name| {
            let at = next;
            next += name.len() + 1;
            (at, name)
        })
        .filter(|(_, name)| !matches!(*name, "" | "."))
        .collect()
}

/// The service with the most specific base directory that holds `file`, the first one
/// configured if several share it; `None` when no service does.
pub fn assign_service<'s>(
    file: &str,
    services: &'s [ServiceDescription],
) -> Option<&'s ServiceDescription> {
    services
        .iter()
        .rev() // `max_by_key` keeps the last of equals
        .filter_map(|sd| Some((base_match(&sd.base_dir_path, file)?.rank(), sd)))
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, sd)| sd)
}

/// Services that own files outside every base directory, through imports.
#[derive(Debug, Default, Clone)]
pub struct Attribution {
    /// File -> names of the services whose base-directory files import it.
    imported_by: HashMap<String, Vec<String>>,
    /// The same where imports lead through the files of other services too.
    reached_by: HashMap<String, Vec<String>>,
}

impl Attribution {
    pub fn new(imported_by: HashMap<String, Vec<String>>) -> Self {
        Self {
            imported_by,
            reached_by: HashMap::new(),
        }
    }

    pub fn with_reached(self, reached_by: HashMap<String, Vec<String>>) -> Self {
        Self { reached_by, ..self }
    }

    /// Whether the service with this name owns or imports `file`.
    pub fn reaches(&self, service: &str, file: &str, services: &[ServiceDescription]) -> bool {
        let mut owners = self.services_of(file, services).into_iter();
        let users = self.reached_by.get(file);
        owners.any(|sd| sd.name == service)
            || users.is_some_and(|names| names.iter().any(|name| name == service))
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

    fn owner(file: &str, bases: &[&str]) -> Option<String> {
        let services: Vec<_> = bases.iter().map(|b| svc(b, b)).collect();
        assign_service(file, &services).map(|s| s.name.clone())
    }

    #[test]
    fn sibling_with_the_same_name_prefix_is_not_claimed() {
        let bases = ["./src/frontend", "./src/frontend-proxy"];
        let got = |file: &str| owner(file, &bases);
        assert_eq!(
            got("./src/frontend-proxy/e.yaml").as_deref(),
            Some(bases[1])
        );
        assert_eq!(got("./src/frontend/e.yaml").as_deref(), Some(bases[0]));
        assert_eq!(got("./src/frontend-old/e.yaml"), None);
        assert_eq!(owner("p/a/app2/x.py", &["a/app"]), None);
        assert_eq!(owner("p/data/app/x.py", &["a/app"]), None);
    }

    #[test]
    fn deepest_base_wins_in_any_order() {
        for bases in [["shop", "shop/order", "."], [".", "shop/order", "shop"]] {
            let got = |file: &str| owner(file, &bases).unwrap();
            assert_eq!(got("/p/shop/order/x.py"), "shop/order");
            assert_eq!(got("/p/shop/orders/x.py"), "shop");
            assert_eq!(got("/p/tools/x.py"), ".");
        }
        // A package named like another service.
        for bases in [["order", "billing"], ["billing", "order"]] {
            let got = owner("p/billing/src/com/order/X.java", &bases);
            assert_eq!(got.as_deref(), Some("billing"));
        }
    }

    #[test]
    fn same_base_keeps_the_first_service() {
        let services = [svc("a", "shop/order"), svc("b", "./shop/order/")];
        let got = assign_service("./shop/order/x.py", &services);
        assert_eq!(got.map(|s| s.name.as_str()), Some("a"));
    }

    #[test]
    fn spellings_of_a_base() {
        for (base, file, holds) in [
            (".", "./x.py", true),
            ("", "/p/x.py", true),
            ("./a/", "./a/x.py", true),
            ("./a", "a/x.py", true),
            ("./a", "./lib/a/x.py", false),
            ("./a", "/p/a/x.py", true),
            ("./a", "/p/./a/x.py", true),
            ("a\\b", "../p/a/b/x.py", true),
            ("a/b", "C:\\p\\a\\b\\x.py", true),
            ("../p/a", "../p/a/x.py", true),
            ("/p/a", "/p/a/x.py", true),
            ("/p/a", "/q/p/a/x.py", false),
            ("p/main.py", "/q/p/main.py", true),
        ] {
            assert_eq!(owner(file, &[base]).is_some(), holds, "{base} {file}");
        }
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
