//! Java adapter for `models::ConfigRoute`: Zuul and Spring Cloud Gateway routes
//! from module resource files (config-server shared files included), and
//! implicit discovery routes from `@EnableZuulProxy`.

mod implicit;
mod scg;
mod zuul;

use std::path::PathBuf;

use models::placeholders::OPEN;
use models::{ConfigRoute, RouteTarget, TargetHint};

use super::properties::{ModuleProperties, module_properties, normalized, read_file};

/// A route as one framework rule found it.
#[derive(Debug, PartialEq)]
struct Found {
    path: Option<String>,
    target_path: Option<String>,
    hint: TargetHint,
    target: RouteTarget,
}

const ZUUL: &str = "zuul";
const SCG: &str = "spring-cloud-gateway";
const JAVA_SOURCES: &str = "/src/main/java/";

/// Routes of the project files `paths`, read from disk.
pub fn routes(paths: &[PathBuf]) -> Vec<ConfigRoute> {
    routes_with(&normalized(paths), |p| std::fs::read_to_string(p).ok())
}

/// Routes of `paths`, reading files with `read`.
pub fn routes_with(paths: &[String], read: impl Fn(&str) -> Option<String>) -> Vec<ConfigRoute> {
    let mut out = Vec::new();
    for m in module_properties(paths, &read) {
        out.extend(explicit(&m, &read));
        out.extend(discovered(&m, paths, &read));
    }
    out
}

/// Routes declared in the module's own and shared resource files.
fn explicit(m: &ModuleProperties, read: &impl Fn(&str) -> Option<String>) -> Vec<ConfigRoute> {
    let own = m.files.iter().map(|f| (f, None));
    let shared = m.shared.iter().map(|f| (f, Some(m.root.clone())));
    let files: Vec<_> = own
        .chain(shared)
        .filter_map(|(file, owner_root)| Some((file, owner_root, read_file(file, read)?)))
        .collect();
    // Each file on its own: in the merged properties one profile hides the filters of another.
    let default = files.iter().map(|(.., p)| scg::default_hint(p)).min();
    let default = default.unwrap_or_default();
    // A default filter runs among those of the route, in an order that is not read.
    let is_known = |p: &String| default == TargetHint::PortAndPath && !p.contains(OPEN);
    let mut out = Vec::new();
    for (file, owner_root, props) in files {
        let found = [
            (ZUUL, zuul::routes(&props, &m.properties)),
            (SCG, scg::routes(&props)),
        ];
        for (framework, routes) in found {
            out.extend(routes.into_iter().map(|r| ConfigRoute {
                file_path: file.clone(),
                owner_root: owner_root.clone(),
                path: r.path,
                target_path: r.target_path.filter(is_known),
                hint: r.hint.min(default),
                framework: framework.to_string(),
                target: r.target,
            }));
        }
    }
    out
}

/// One `Discovered` route per `@EnableZuulProxy` class, unless all services are ignored.
fn discovered(
    m: &ModuleProperties,
    paths: &[String],
    read: &impl Fn(&str) -> Option<String>,
) -> Vec<ConfigRoute> {
    if zuul::ignores_all(&m.properties) {
        return vec![];
    }
    let sources = format!("{}{JAVA_SOURCES}", m.root);
    paths
        .iter()
        .filter(|p| p.starts_with(&sources) && p.ends_with(".java"))
        .filter(|p| read(p).is_some_and(|code| implicit::enables_proxy(&code)))
        .map(|p| ConfigRoute {
            file_path: p.clone(),
            owner_root: None,
            path: None,
            target_path: None,
            hint: TargetHint::None,
            framework: ZUUL.to_string(),
            target: RouteTarget::Discovered,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const POM: &str = "<project><artifactId>{}</artifactId></project>";

    fn files(extra: &[(&str, &str)]) -> HashMap<String, String> {
        let mut f: HashMap<String, String> = ["config", "gateway"]
            .iter()
            .map(|m| (format!("p/{m}/pom.xml"), POM.replace("{}", m)))
            .collect();
        for (p, t) in extra {
            f.insert(p.to_string(), t.to_string());
        }
        f
    }

    fn run(f: &HashMap<String, String>) -> Vec<ConfigRoute> {
        let mut paths: Vec<String> = f.keys().cloned().collect();
        paths.sort();
        routes_with(&paths, |p| f.get(p).cloned())
    }

    #[test]
    fn piggymetrics_shared_gateway_file() {
        let f = files(&[
            (
                "p/config/src/main/resources/application.yml",
                "spring.cloud.config.server.native.search-locations: classpath:/shared",
            ),
            (
                "p/config/src/main/resources/shared/gateway.yml",
                "zuul:\n  ignoredServices: '*'\n  routes:\n    account-service:\n      path: /accounts/**\n      serviceId: account-service",
            ),
            (
                "p/gateway/src/main/resources/bootstrap.yml",
                "spring.application.name: gateway",
            ),
            (
                "p/gateway/src/main/java/G.java",
                "@EnableZuulProxy class G {}",
            ),
        ]);
        let got = run(&f);
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].owner_root.as_deref(), Some("p/gateway"));
        assert_eq!(
            got[0].target,
            RouteTarget::ServiceId("account-service".into())
        );
    }

    #[test]
    fn annotation_only_gives_discovered_route() {
        let f = files(&[(
            "p/gateway/src/main/java/G.java",
            "@EnableZuulProxy class G {}",
        )]);
        let got = run(&f);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].target, RouteTarget::Discovered);
        assert_eq!(got[0].file_path, "p/gateway/src/main/java/G.java");
    }

    #[test]
    fn profile_file_routes() {
        let f = files(&[(
            "p/gateway/src/main/resources/application-dev.yml",
            "spring:\n  cloud:\n    gateway:\n      routes:\n        - id: f\n          uri: lb://flight\n          predicates:\n            - Path=/api/flight/**",
        )]);
        let got = run(&f);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].framework, SCG);
        assert_eq!(got[0].path.as_deref(), Some("/api/flight/**"));
        assert_eq!(got[0].hint, TargetHint::PortAndPath);
    }

    #[test]
    fn default_filter_of_another_file_rewrites_every_path() {
        let f = files(&[
            (
                "p/gateway/src/main/resources/application-dev.yml",
                "spring.cloud.gateway.routes[0]:\n  uri: http://localhost:81\n  predicates[0]: Path=/a/**",
            ),
            (
                "p/gateway/src/main/resources/application.yml",
                "spring.cloud.gateway.default-filters[0]: TokenRelay",
            ),
            (
                "p/gateway/src/main/resources/application-docker.yml",
                "spring.cloud.gateway.default-filters[0]: StripPrefix=1",
            ),
        ]);
        let got = run(&f);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].hint, TargetHint::Port);
        assert_eq!(got[0].target_path, None);
    }
}
