//! Maven and Gradle modules of a project: root, own name, project dependencies.

use std::sync::OnceLock;

use regex::Regex;

const MAVEN: &str = "pom.xml";
const GRADLE: &[&str] = &["build.gradle", "build.gradle.kts"];

/// One build module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    /// The build file's directory, spelled as the project's file paths.
    pub root: String,
    /// Maven artifactId, or the directory name for Gradle.
    pub name: String,
    /// Names of the modules it depends on; may name external artifacts.
    pub dependencies: Vec<String>,
}

/// A module for a build file, `None` for other files.
pub fn module(path: &str, text: &str) -> Option<Module> {
    let path = path.replace('\\', "/");
    let (root, file) = path.rsplit_once('/').unwrap_or((".", path.as_str()));
    let dir_name = root.rsplit('/').next().unwrap_or(root).to_string();
    let (name, dependencies) = if file == MAVEN {
        (
            maven_name(text).unwrap_or(dir_name),
            maven_dependencies(text),
        )
    } else if GRADLE.contains(&file) {
        (dir_name, gradle_dependencies(text))
    } else {
        return None;
    };
    Some(Module {
        root: root.to_string(),
        name,
        dependencies,
    })
}

fn regex(cell: &'static OnceLock<Option<Regex>>, pattern: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(pattern).ok()).as_ref()
}

fn artifact_ids(text: &str) -> impl Iterator<Item = String> + '_ {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    regex(&RE, r"<artifactId>\s*([^<\s]+)\s*</artifactId>")
        .into_iter()
        .flat_map(move |re| re.captures_iter(text))
        .map(|c| c[1].to_string())
}

/// The first artifactId outside `<parent>`.
fn maven_name(text: &str) -> Option<String> {
    let own = match (text.find("<parent>"), text.find("</parent>")) {
        (Some(start), Some(end)) if start < end => format!("{}{}", &text[..start], &text[end..]),
        _ => text.to_string(),
    };
    artifact_ids(&own).next()
}

/// artifactIds inside every `<dependencies>` block.
fn maven_dependencies(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<dependencies>") {
        let block = &rest[start..];
        let end = block.find("</dependencies>").unwrap_or(block.len());
        out.extend(artifact_ids(&block[..end]));
        rest = &block[end..];
    }
    out
}

/// `project(':a:b')` and `project(path: ':b')`, by last path segment.
fn gradle_dependencies(text: &str) -> Vec<String> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = r#"project\s*\(\s*(?:path\s*[:=]\s*)?['"]([^'"]+)['"]"#;
    regex(&RE, pattern)
        .into_iter()
        .flat_map(|re| re.captures_iter(text))
        .filter_map(|c| c[1].rsplit(':').next().map(str::to_string))
        .filter(|name| !name.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const POM: &str = "<project><parent><artifactId>spring-boot-starter-parent</artifactId></parent>\
        <artifactId>order</artifactId><dependencies><dependency><artifactId>common</artifactId>\
        </dependency></dependencies><build><plugins><plugin><artifactId>x</artifactId></plugin>\
        </plugins></build></project>";

    #[test]
    fn maven_module() {
        let m = module("p/order/pom.xml", POM);
        let want = Module {
            root: "p/order".into(),
            name: "order".into(),
            dependencies: vec!["common".into()],
        };
        assert_eq!(m, Some(want));
    }

    #[test]
    fn gradle_module() {
        let text = "dependencies {\n implementation project(':libs:common')\n api project(path: ':shared')\n}";
        let m = module("p/app/build.gradle.kts", text).map(|m| (m.name, m.dependencies));
        let deps = vec!["common".to_string(), "shared".to_string()];
        assert_eq!(m, Some(("app".to_string(), deps)));
    }

    #[test]
    fn other_file_is_no_module() {
        assert_eq!(module("p/app/README.md", ""), None);
    }
}
