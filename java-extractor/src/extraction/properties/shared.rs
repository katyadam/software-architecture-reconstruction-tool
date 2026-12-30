//! Spring Cloud Config native shared files. A config-server module with
//! `search-locations: classpath:/<dir>` serves `<dir>/<app>.*` to the module
//! whose `spring.application.name` is `<app>`, and `<dir>/application.*` to all. With
//! `{application}` in `<dir>`, both only to `<app>`.

use models::placeholders::Properties;

const SEARCH_LOCATIONS: &str = "spring.cloud.config.server.native.search-locations";
const SEARCH_LOCATIONS_CAMEL: &str = "spring.cloud.config.server.native.searchLocations";
/// Stands for the name of the application in a location.
const APPLICATION: &str = "{application}";
pub(super) const APP_NAME: &str = "spring.application.name";
const CLASSPATH: &str = "classpath:";
const RESOURCES: &str = "/src/main/resources/";
const EXTENSIONS: &[&str] = &["yml", "yaml", "properties"];
const SHARED_BY_ALL: &str = "application";

/// Directory prefixes (ending in `/`) served by config-server modules,
/// from `(module root, own properties)` pairs, with the placeholders of the locations.
pub fn served_dirs<'a>(modules: impl Iterator<Item = (&'a str, &'a Properties)>) -> Vec<String> {
    let mut out = Vec::new();
    for (root, props) in modules {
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

/// Whether `key` sets search locations. A YAML list has `[0]` after the key.
fn is_location(key: &str) -> bool {
    let key = key.split('[').next().unwrap_or(key);
    [SEARCH_LOCATIONS, SEARCH_LOCATIONS_CAMEL].contains(&key)
}

/// Whether `path` lies directly in a served directory. A placeholder stands for any text.
pub fn is_served(path: &str, served: &[String]) -> bool {
    let is_match = |(name, part): (&str, &str)| match (part.split_once('{'), part.rsplit_once('}'))
    {
        (Some((start, _)), Some((_, end))) => name.starts_with(start) && name.ends_with(end),
        _ => name == part,
    };
    let folder: Vec<&str> = folder(path).split('/').collect();
    served.iter().any(|dir| {
        let parts = dir.split('/');
        parts.clone().count() == folder.len() && folder.iter().copied().zip(parts).all(is_match)
    })
}

/// Shared files for the module with properties `props`: `application.*` and `<app>.*`. A config
/// server gets none, and nobody those below a placeholder without a known value.
pub fn files_for(served: &[String], paths: &[String], props: &Properties) -> Vec<String> {
    if props.keys().any(|key| is_location(key)) {
        return Vec::new();
    }
    let app = props.get(APP_NAME).map(String::as_str);
    let dirs = served
        .iter()
        .map(|dir| dir.replace(APPLICATION, app.unwrap_or(APPLICATION)));
    let dirs: Vec<String> = dirs.collect();
    paths
        .iter()
        .filter(|p| dirs.iter().any(|dir| dir == folder(p)))
        .filter(|p| match stem(p) {
            Some(s) => s == SHARED_BY_ALL || Some(s) == app,
            None => false,
        })
        .cloned()
        .collect()
}

/// The directory of `path`, with the `/` at its end.
fn folder(path: &str) -> &str {
    &path[..path.rfind('/').map_or(0, |at| at + 1)]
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

    #[test]
    fn placeholders_in_a_location() {
        let root = "p/config/src/main/resources";
        let location =
            "classpath:/s,classpath:/s/{application},classpath:/s/{application}/x-{profile}";
        let config = props(&[(SEARCH_LOCATIONS, location)]);
        let dirs = served_dirs([("p/config", &config)].into_iter());
        let files = [
            "a.yml",
            "a/a.yml",
            "a/application.yml",
            "a/x-dev/a.yml",
            "b/application.yml",
        ];
        let paths = files.map(|f| format!("{root}/s/{f}"));
        assert!(paths.iter().all(|path| is_served(path, &dirs)));
        for own in ["application.yml", "t/a/application.yml", "s/a/y/a.yml"] {
            assert!(!is_served(&format!("{root}/{own}"), &dirs), "{own}");
        }
        assert_eq!(
            files_for(&dirs, &paths, &props(&[(APP_NAME, "a")])),
            paths[..3]
        );
        assert!(files_for(&dirs, &paths, &props(&[(APP_NAME, "c")])).is_empty());
        assert!(files_for(&dirs, &paths, &props(&[])).is_empty());
        assert!(files_for(&dirs, &paths, &config).is_empty());
    }
}
