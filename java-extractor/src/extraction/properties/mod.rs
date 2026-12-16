//! Java adapter for `models::placeholders`: one property scope per build module,
//! from its `src/main/resources` files and those of the project modules it
//! depends on (a shared `common` module, say). Own values win.

mod modules;
mod parse;

use std::collections::BTreeSet;
use std::path::PathBuf;

use models::placeholders::{Properties, PropertyScopes};

use modules::{Module, module};

const RESOURCES: &str = "/src/main/resources/";
const BUILD_FILES: &[&str] = &["pom.xml", "build.gradle", "build.gradle.kts"];
const APPLICATION_PREFIX: &str = "application";

/// Scopes for the project files `paths`, read from disk.
pub fn scopes(paths: &[PathBuf]) -> PropertyScopes {
    let paths: Vec<String> = paths
        .iter()
        .filter_map(|p| p.to_str())
        .map(|p| p.replace('\\', "/"))
        .collect();
    scopes_with(&paths, |p| std::fs::read_to_string(p).ok())
}

/// Scopes for `paths`, reading build and resource files with `read`.
pub fn scopes_with(paths: &[String], read: impl Fn(&str) -> Option<String>) -> PropertyScopes {
    let modules: Vec<Module> = paths
        .iter()
        .filter(|p| BUILD_FILES.contains(&file_name(p)))
        .filter_map(|p| module(p, &read(p)?))
        .collect();
    let own: Vec<Properties> = modules
        .iter()
        .map(|m| own_properties(m, paths, &read))
        .collect();
    let mut out = PropertyScopes::default();
    for i in 0..modules.len() {
        let props = classpath(i, &modules, &own, &mut BTreeSet::new());
        if !props.is_empty() {
            out.add(&modules[i].root, props);
        }
    }
    out
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The module's resource files, `application*` last so they override the rest.
fn own_properties(
    m: &Module,
    paths: &[String],
    read: &impl Fn(&str) -> Option<String>,
) -> Properties {
    let prefix = format!("{}{RESOURCES}", m.root);
    let mut files: Vec<&String> = paths.iter().filter(|p| p.starts_with(&prefix)).collect();
    files.sort_by_key(|p| (file_name(p).starts_with(APPLICATION_PREFIX), p.as_str()));
    let mut out = Properties::new();
    for path in files {
        let parsed = match path.rsplit_once('.').map(|(_, ext)| ext) {
            Some("properties") => read(path).map(|t| parse::properties_file(&t)),
            Some("yml" | "yaml") => read(path).map(|t| parse::yaml_file(&t)),
            _ => None,
        };
        out.extend(parsed.unwrap_or_default());
    }
    out
}

/// Dependencies' properties first, recursively, then the module's own on top.
fn classpath(
    i: usize,
    modules: &[Module],
    own: &[Properties],
    seen: &mut BTreeSet<usize>,
) -> Properties {
    seen.insert(i);
    let mut out = Properties::new();
    for dep in &modules[i].dependencies {
        for j in 0..modules.len() {
            if modules[j].name == *dep && !seen.contains(&j) {
                out.extend(classpath(j, modules, own, seen));
            }
        }
    }
    out.extend(own[i].clone());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn pom(name: &str, deps: &[&str]) -> String {
        let deps: String = deps
            .iter()
            .map(|d| format!("<dependency><artifactId>{d}</artifactId></dependency>"))
            .collect();
        format!(
            "<project><artifactId>{name}</artifactId><dependencies>{deps}</dependencies></project>"
        )
    }

    fn project() -> HashMap<String, String> {
        let files = [
            ("p/order/pom.xml", pom("order", &["common", "spring-kafka"])),
            ("p/common/pom.xml", pom("common", &["order"])),
            ("p/stock/pom.xml", pom("stock", &[])),
            (
                "p/common/src/main/resources/shared.properties",
                "t=t_order\nk=shared".into(),
            ),
            (
                "p/order/src/main/resources/application.yml",
                "k: own".into(),
            ),
            (
                "p/order/src/test/resources/application.properties",
                "t=test".into(),
            ),
        ];
        files.into_iter().map(|(p, t)| (p.to_string(), t)).collect()
    }

    #[test]
    fn shared_module_on_classpath() {
        let files = project();
        let mut paths: Vec<String> = files.keys().cloned().collect();
        paths.sort();
        let s = scopes_with(&paths, |p| files.get(p).cloned());
        assert_eq!(s.resolve("p/order/src/main/java/A.java", "${t}"), "t_order");
        assert_eq!(s.resolve("p/order/src/main/java/A.java", "${k}"), "own");
        assert_eq!(s.resolve("p/common/src/main/java/C.java", "${k}"), "shared");
        assert_eq!(s.resolve("p/stock/src/main/java/S.java", "${t}"), "t");
    }
}
