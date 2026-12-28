use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::ir::project_root;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ConfigurationData {
    pub service_descriptions: Vec<ServiceDescription>,
}

impl ConfigurationData {
    pub fn base_dirs(&self) -> impl Iterator<Item = &str> {
        let services = self.service_descriptions.iter();
        services.map(|s| s.base_dir_path.as_str())
    }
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
    /// Ends below the project root, or is the root itself: `.`.
    below: bool,
    depth: usize,
    /// Bytes between the end of the base directory and the project root.
    distance: usize,
    /// Byte offsets of the base directory in the path.
    pub start: usize,
    pub end: usize,
}

impl BaseMatch {
    /// The highest rank owns the file: a base below the project root, then the deepest base,
    /// then the one nearest the root.
    pub fn rank(&self) -> (bool, usize, Reverse<usize>) {
        (self.below, self.depth, Reverse(self.distance))
    }

    /// If the project itself is `base`, its directory there, not a package of that name in it.
    fn starting_at_root(self, base: &str, file: &str) -> Self {
        let root = self.end.saturating_sub(self.distance);
        match match_from(base, &file[..root], || root) {
            Some(BaseMatch { start, end, .. }) if self.below => Self { start, end, ..self },
            _ => self,
        }
    }
}

/// `base` in `file` by whole path components. The base may be a fragment of the path, unless
/// both name the same start: `/x`, or `./x` for a file `./..`. `.` and the empty base hold
/// every file. A directory above the project may only happen to have the name of a service: one
/// below it goes first, see also `project_root::is_foreign`.
pub fn base_match(base: &str, file: &str) -> Option<BaseMatch> {
    let root = || file.len() - project_root::below(file).len();
    let found = match_from(base, file, root)?;
    if project_root::is_foreign(base) {
        return found.below.then_some(found);
    }
    Some(found.starting_at_root(base, file))
}

/// `base_match` where the first `root` bytes of `file` lead to the project.
pub(crate) fn match_from(
    base: &str,
    file: &str,
    root: impl FnOnce() -> usize,
) -> Option<BaseMatch> {
    let wanted = components(base);
    let depth = wanted.len();
    if depth == 0 {
        return Some(BaseMatch {
            below: true,
            depth,
            distance: 0,
            start: 0,
            end: 0,
        });
    }
    let dirs = components(file);
    let same = |w: &&[(usize, &str)]| w.iter().zip(&wanted).all(|(d, b)| d.1 == b.1);
    let end = |w: &[(usize, &str)]| w.last().map_or(0, |(at, name)| at + name.len());
    let rooted = is_rooted(base, file);
    // A rooted base starts where the path does.
    let places = if rooted { 1 } else { dirs.len() };
    let mut found = dirs.windows(depth).take(places).filter(same).peekable();
    found.peek()?;
    let root = root();
    let dirs = found.clone().find(|w| end(w) > root).or(found.last())?;
    Some(BaseMatch {
        below: end(dirs) > root,
        depth,
        distance: end(dirs).abs_diff(root),
        start: if rooted { 0 } else { dirs[0].0 },
        end: end(dirs),
    })
}

/// Do `base` and `file` name the same start?
pub(crate) fn is_rooted(base: &str, file: &str) -> bool {
    let from_here = |path: &str| path.split(['/', '\\']).next() == Some(".");
    base.starts_with(['/', '\\']) || (from_here(base) && from_here(file))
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
    /// Files that another file of the same service imports, tests aside.
    used_at_home: HashSet<String>,
    /// Host name -> the one service it stands for, beside the hosts of configured urls. In lower
    /// case, `-` for `_`.
    pub hosts: BTreeMap<String, String>,
}

impl Attribution {
    pub fn new(imported_by: HashMap<String, Vec<String>>) -> Self {
        Self {
            imported_by,
            ..Self::default()
        }
    }

    pub fn with_reached(self, reached_by: HashMap<String, Vec<String>>) -> Self {
        Self { reached_by, ..self }
    }

    pub fn with_used_at_home(self, used_at_home: HashSet<String>) -> Self {
        Self {
            used_at_home,
            ..self
        }
    }

    pub fn is_used_at_home(&self, file: &str) -> bool {
        self.used_at_home.contains(file)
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

    /// The base that owns `file` in a project at `root`.
    fn owner_in<'b>(root: &str, file: &str, bases: &[&'b str]) -> Option<&'b str> {
        let file = format!("{root}/{file}");
        let found = |b: &&'b str| Some((match_from(b, &file, || root.len() + 1)?.rank(), *b));
        let owner = bases.iter().filter_map(found).max_by_key(|(rank, _)| *rank);
        owner.map(|(_, base)| base)
    }

    #[test]
    fn a_base_below_the_project_wins() {
        for root in ["/w/beta/shop", "/w/beta", "../beta", "beta"] {
            for bases in [["alpha", "beta"], ["beta", "alpha"]] {
                assert_eq!(owner_in(root, "alpha/x.py", &bases), Some("alpha"));
                assert_eq!(owner_in(root, "beta/x.py", &bases), Some("beta"));
                assert_eq!(owner_in(root, "beta/src/alpha/x.py", &bases), Some("beta"));
            }
            let nested = ["beta", "alpha", "alpha/beta"];
            assert_eq!(
                owner_in(root, "alpha/beta/x.py", &nested),
                Some("alpha/beta")
            );
            assert_eq!(owner_in(root, "alpha/x.py", &nested), Some("alpha"));
            assert_eq!(owner_in(root, "x.py", &["beta", "."]), Some("."));
        }
    }

    #[test]
    fn a_package_does_not_hide_the_directory_of_the_service() {
        let file = "/w/cart/src/test/java/com/cart/A.java";
        let start = |base: &str| {
            let found = match_from(base, file, || "/w/cart/".len())?;
            Some(&file[found.starting_at_root(base, file).end..])
        };
        assert_eq!(start("cart"), Some("/src/test/java/com/cart/A.java"));
        assert_eq!(start("src"), Some("/test/java/com/cart/A.java"));
        assert_eq!(start("/w/cart"), Some("/src/test/java/com/cart/A.java"));
        assert_eq!(start("."), Some(file));
    }

    #[test]
    fn a_base_at_or_above_the_project_still_holds_it() {
        assert_eq!(owner_in("x/cart", "a.py", &["cart"]), Some("cart"));
        assert_eq!(
            owner_in("x/cart", "job/a.py", &["cart", "job"]),
            Some("job")
        );
        assert_eq!(
            owner_in("/w/shop", "cart/a.py", &["shop/cart"]),
            Some("shop/cart")
        );
        assert_eq!(owner_in("/w/shop", "a.py", &["/w/shop"]), Some("/w/shop"));
        assert_eq!(
            owner_in("/shop/cart", "a.py", &["shop", "cart"]),
            Some("cart")
        );
        assert_eq!(owner_in("/w/shop", "w/shop/a.py", &["/shop"]), None);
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
