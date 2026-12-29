//! Java adapter for `models::placeholders`: one property scope per build module,
//! from its `src/main/resources` files and those of the project modules it
//! depends on (a shared `common` module, say). Own values win. Config-server
//! shared files (`shared.rs`) sit under a module's own values.

mod context_path;
mod libraries;
mod modules;
mod parse;
mod server_port;
mod shared;

pub use context_path::context_path;
pub use server_port::server_port;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use models::placeholders::{Properties, PropertyScopes};

use modules::{Module, inherits, module};

const RESOURCES: &str = "/src/main/resources/";
const BUILD_FILES: &[&str] = &["pom.xml", "build.gradle", "build.gradle.kts"];
const APPLICATION_PREFIX: &str = "application";

/// One build module with its merged properties and the files they came from.
pub(crate) struct ModuleProperties {
    pub root: String,
    pub properties: Properties,
    /// Own resource files; directories a config server serves are left out.
    pub files: Vec<String>,
    /// Config-server shared files served to this module.
    pub shared: Vec<String>,
    /// Indexes of the modules it depends on, directly or not, and its own.
    uses: BTreeSet<usize>,
    /// The build around it gives it dependencies.
    inherits: bool,
}

/// Scopes for the project files `paths`, read from disk.
pub fn scopes(paths: &[PathBuf]) -> PropertyScopes {
    scopes_with(&normalized(paths), |p| std::fs::read_to_string(p).ok())
}

pub(crate) fn normalized(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .filter_map(|p| p.to_str())
        .map(|p| p.replace('\\', "/"))
        .collect()
}

/// Scopes for `paths`, reading build and resource files with `read`.
pub fn scopes_with(paths: &[String], read: impl Fn(&str) -> Option<String>) -> PropertyScopes {
    let mut out = PropertyScopes::default();
    let modules = module_properties(paths, &read);
    let added = libraries::from_services(&modules);
    let configured = modules.iter().filter(|m| !m.properties.is_empty());
    let configured: Vec<String> = configured.map(|m| m.root.clone()).collect();
    for (mut m, added) in modules.into_iter().zip(added) {
        // ponytail: it then has all properties of the module around it, also those it does not
        // depend on; put the inherited modules on its classpath if a project needs that.
        let is_inside = |root: &String| root.is_empty() || Path::new(&m.root).starts_with(root);
        let is_inside = configured.iter().any(is_inside);
        if m.properties.is_empty() && m.inherits && is_inside {
            continue;
        }
        m.properties.extend(added);
        // An empty scope hides that of the module around it.
        if !m.properties.is_empty() || is_inside {
            out.add(&m.root, m.properties);
        }
    }
    out
}

/// Every build module of `paths` with its merged properties.
pub(crate) fn module_properties(
    paths: &[String],
    read: &impl Fn(&str) -> Option<String>,
) -> Vec<ModuleProperties> {
    let modules: Vec<Module> = paths
        .iter()
        .filter(|p| BUILD_FILES.contains(&file_name(p)))
        .filter_map(|p| module(p, &read(p)?))
        .collect();
    let files: Vec<Vec<String>> = modules.iter().map(|m| resource_files(m, paths)).collect();
    let own: Vec<Properties> = files.iter().map(|f| read_files(f, read)).collect();
    let served = shared::served_dirs(modules.iter().map(|m| m.root.as_str()).zip(&own));
    let files: Vec<Vec<String>> = files
        .into_iter()
        .map(|f| {
            f.into_iter()
                .filter(|p| !shared::is_served(p, &served))
                .collect()
        })
        .collect();
    let own: Vec<Properties> = files.iter().map(|f| read_files(f, read)).collect();
    let mut out = Vec::new();
    for (i, files) in files.into_iter().enumerate() {
        let mut uses = BTreeSet::new();
        let props = classpath(i, &modules, &own, &mut uses);
        let shared = shared::files_for(&served, paths, &props);
        let mut properties = read_files(&shared, read);
        properties.extend(props);
        out.push(ModuleProperties {
            root: modules[i].root.clone(),
            properties,
            files,
            shared,
            uses,
            inherits: inherits(&modules[i].root, &modules),
        });
    }
    out
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn resource_files(m: &Module, paths: &[String]) -> Vec<String> {
    let prefix = format!("{}{RESOURCES}", m.root);
    paths
        .iter()
        .filter(|p| p.starts_with(&prefix))
        .cloned()
        .collect()
}

/// Properties of `files`, `application*` last so they override the rest.
fn read_files(files: &[String], read: &impl Fn(&str) -> Option<String>) -> Properties {
    let mut files: Vec<&String> = files.iter().collect();
    files.sort_by_key(|p| (file_name(p).starts_with(APPLICATION_PREFIX), p.as_str()));
    let mut out = Properties::new();
    for path in files {
        out.extend(read_file(path, read).unwrap_or_default());
    }
    out
}

/// One `.properties` or YAML file, flattened; `None` for other files.
pub(crate) fn read_file(path: &str, read: &impl Fn(&str) -> Option<String>) -> Option<Properties> {
    match path.rsplit_once('.').map(|(_, ext)| ext) {
        Some("properties") => read(path).map(|t| parse::properties_file(&t)),
        Some("yml" | "yaml") => read(path).map(|t| parse::yaml_file(&t)),
        _ => None,
    }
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

    #[test]
    fn properties_of_the_module_around() {
        let app = |dir: &str| format!("{dir}/src/main/resources/application.yml");
        let files = HashMap::from([
            ("p/pom.xml".to_string(), pom("root", &[])),
            (app("p"), "k: root".to_string()),
            ("p/a/pom.xml".to_string(), pom("a", &[])),
            ("p/uses/pom.xml".to_string(), pom("uses", &["root"])),
            ("p/both/pom.xml".to_string(), pom("both", &["root"])),
            ("p/both/build.gradle".to_string(), String::new()),
        ]);
        let paths: Vec<String> = files.keys().cloned().collect();
        let s = scopes_with(&paths, |p| files.get(p).cloned());
        assert!(!s.resolves("p/a/src/main/java/A.java", "${k}"));
        for dir in ["src", "sub", "uses", "both"] {
            assert_eq!(s.resolve(&format!("p/{dir}/A.java"), "${k}"), "root");
        }
    }

    #[test]
    fn library_gets_only_what_its_services_agree_on() {
        let app = |name: &str| format!("p/{name}/src/main/resources/application.yml");
        let files = HashMap::from([
            ("p/a/pom.xml".to_string(), pom("a", &["lib"])),
            ("p/b/pom.xml".to_string(), pom("b", &["lib"])),
            ("p/lib/pom.xml".to_string(), pom("lib", &[])),
            (app("a"), "same: x\ndiffers: a\nonly: a\n".to_string()),
            (app("b"), "same: x\ndiffers: b\n".to_string()),
        ]);
        let paths: Vec<String> = files.keys().cloned().collect();
        let s = scopes_with(&paths, |p| files.get(p).cloned());
        let file = "p/lib/src/main/java/L.java";
        assert_eq!(s.resolve(file, "${same}"), "x");
        assert_eq!(s.resolve(file, "${none:d}"), "d");
        for raw in ["${differs}", "${differs:d}", "${only:d}"] {
            assert!(!s.resolves(file, raw), "{raw}");
        }
        assert_eq!(s.resolve("p/b/src/main/java/B.java", "${only:d}"), "d");
    }
}
