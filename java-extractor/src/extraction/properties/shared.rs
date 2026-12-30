//! Spring Cloud Config native shared files. A config-server module with
//! `search-locations: classpath:/<dir>` serves `<dir>/<app>.*` to the module
//! whose `spring.application.name` is `<app>`, and `<dir>/application.*` to all.

use models::placeholders::Properties;

const SEARCH_LOCATIONS: &str = "spring.cloud.config.server.native.search-locations";
const SEARCH_LOCATIONS_CAMEL: &str = "spring.cloud.config.server.native.searchLocations";
const APP_NAME: &str = "spring.application.name";
const CLASSPATH: &str = "classpath:";
const RESOURCES: &str = "/src/main/resources/";
const EXTENSIONS: &[&str] = &["yml", "yaml", "properties"];
const SHARED_BY_ALL: &str = "application";

/// Directory prefixes (ending in `/`) served by config-server modules,
/// from `(module root, own properties)` pairs.
pub fn served_dirs<'a>(modules: impl Iterator<Item = (&'a str, &'a Properties)>) -> Vec<String> {
    let mut out = Vec::new();
    for (root, props) in modules {
        // A YAML list has `[0]` after the key.
        let is_location = |key: &str| {
            let key = key.split('[').next().unwrap_or(key);
            [SEARCH_LOCATIONS, SEARCH_LOCATIONS_CAMEL].contains(&key)
        };
        let locations = props.iter().filter(|(key, _)| is_location(key));
        for loc in locations.flat_map(|(_, l)| l.split(',')).map(str::trim) {
            if let Some(dir) = loc.strip_prefix(CLASSPATH) {
                let dir = dir.trim_matches('/');
                out.push(format!("{root}{RESOURCES}{dir}/").replace("//", "/"));
            }
        }
    }
    out
}

/// Whether `path` lies directly in a served directory.
pub fn is_served(path: &str, served: &[String]) -> bool {
    served.iter().any(|dir| {
        path.strip_prefix(dir.as_str())
            .is_some_and(|rest| !rest.contains('/'))
    })
}

/// Shared files for the module with properties `props`: `application.*` and `<app>.*`.
pub fn files_for(served: &[String], paths: &[String], props: &Properties) -> Vec<String> {
    let app = props.get(APP_NAME).map(String::as_str);
    paths
        .iter()
        .filter(|p| is_served(p, served))
        .filter(|p| match stem(p) {
            Some(s) => s == SHARED_BY_ALL || Some(s) == app,
            None => false,
        })
        .cloned()
        .collect()
}

/// File name without a config extension; `None` for other files.
fn stem(path: &str) -> Option<&str> {
    let name = path.rsplit('/').next()?;
    let (stem, ext) = name.rsplit_once('.')?;
    EXTENSIONS.contains(&ext).then_some(stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, &str)]) -> Properties {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn served_dir_from_classpath_location() {
        let cfg = props(&[(SEARCH_LOCATIONS, "classpath:/shared")]);
        let dirs = served_dirs([("p/config", &cfg)].into_iter());
        assert_eq!(dirs, vec!["p/config/src/main/resources/shared/"]);
        assert!(is_served(
            "p/config/src/main/resources/shared/gateway.yml",
            &dirs
        ));
        assert!(!is_served(
            "p/config/src/main/resources/application.yml",
            &dirs
        ));
    }

    #[test]
    fn files_for_app_and_shared_application() {
        let dirs = vec!["p/config/src/main/resources/shared/".to_string()];
        let paths: Vec<String> = ["gateway.yml", "application.yml", "account-service.yml"]
            .iter()
            .map(|f| format!("{}{f}", dirs[0]))
            .collect();
        let got = files_for(&dirs, &paths, &props(&[(APP_NAME, "gateway")]));
        assert_eq!(got, vec![paths[0].clone(), paths[1].clone()]);
    }
}
