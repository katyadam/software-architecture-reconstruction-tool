//! Maven and Gradle modules of a project: root, own name, project dependencies.

use std::path::Path;
use std::sync::OnceLock;

use models::placeholders::closing;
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
    /// artifactId of the Maven parent.
    pub parent: Option<String>,
    /// A Gradle build that gives the modules under it dependencies on project modules.
    pub shares: bool,
}

/// Whether a build around the one in `root` gives it dependencies on project modules, or is one
/// itself: `project(':')`. A Maven and a Gradle build can share a directory.
pub fn inherits(root: &str, modules: &[Module]) -> bool {
    let is_project = |dep: &String| modules.iter().any(|m| m.name == *dep);
    let gives = |o: &Module| o.dependencies.iter().any(is_project) || inherits(&o.root, modules);
    let is_around = |o: &&Module| o.root != root && Path::new(root).starts_with(&o.root);
    let inherits_from = |o: &Module| {
        o.shares
            || modules.iter().filter(|m| m.root == root).any(|m| {
                m.dependencies.iter().any(String::is_empty)
                    || m.parent.as_ref() == Some(&o.name) && gives(o)
            })
    };
    modules.iter().filter(is_around).any(inherits_from)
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
        parent: around(text, "parent").and_then(|(_, parent, _)| artifact_ids(parent).next()),
        shares: file != MAVEN && shares(text),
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
    artifact_ids(&without(text, "parent")).next()
}

/// The text before the first element `tag`, in it and after it.
fn around<'a>(text: &'a str, tag: &str) -> Option<(&'a str, &'a str, &'a str)> {
    let (before, rest) = text.split_once(&format!("<{tag}>"))?;
    let (inside, after) = rest.split_once(&format!("</{tag}>"))?;
    Some((before, inside, after))
}

fn without(text: &str, tag: &str) -> String {
    around(text, tag).map_or_else(|| text.to_string(), |(a, _, b)| format!("{a}{b}"))
}

/// artifactIds inside every `<dependencies>` block. A managed dependency is only a version.
fn maven_dependencies(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let text = without(text, "dependencyManagement");
    let mut rest = text.as_str();
    while let Some(start) = rest.find("<dependencies>") {
        let block = &rest[start..];
        let end = block.find("</dependencies>").unwrap_or(block.len());
        out.extend(artifact_ids(&block[..end]));
        rest = &block[end..];
    }
    out
}

/// Whether a block for all modules under this one names a project module.
fn shares(text: &str) -> bool {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    let re = regex(&RE, r"\b(?:sub|all)projects\s*\{");
    let mut blocks = re.into_iter().flat_map(|re| re.split(text).skip(1));
    blocks.any(|rest| !gradle_dependencies(&rest[..closing(rest).unwrap_or(0)]).is_empty())
}

/// `project(':a:b')` and `project(path: ':b')`, by last path segment, empty for the root.
fn gradle_dependencies(text: &str) -> Vec<String> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = r#"project\s*\(\s*(?:path\s*[:=]\s*)?['"]([^'"]+)['"]"#;
    regex(&RE, pattern)
        .into_iter()
        .flat_map(|re| re.captures_iter(text))
        .filter_map(|c| c[1].rsplit(':').next().map(str::to_string))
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
            parent: Some("spring-boot-starter-parent".into()),
            shares: false,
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
    fn dependencies_from_the_build_around() {
        let inherits = |root: &str, inner: &str, file: &str| {
            let around = module(&format!("p/{file}"), root);
            let module = |dir: &str, text: &str| module(&format!("p/{dir}/{file}"), text);
            let modules = [around, module("common", ""), module("app", inner)];
            let modules: Vec<Module> = modules.into_iter().flatten().collect();
            super::inherits("p/app", &modules)
        };
        let gradle = |root: &str, inner: &str| inherits(root, inner, "build.gradle");
        let block = "subprojects {\n dependencies { api project(':common') }\n}";
        assert!(gradle(block, "") && gradle("", "dependencies { api project(':') }"));
        assert!(!gradle(
            "subprojects { }\ndependencies { api project(':common') }",
            ""
        ));
        let maven = |root: &str, inner: &str| inherits(root, inner, "pom.xml");
        let deps = "<dependencies><artifactId>common</artifactId></dependencies>";
        let root = format!("<artifactId>root</artifactId>{deps}");
        let child = "<parent><artifactId>root</artifactId></parent><artifactId>app</artifactId>";
        assert!(maven(&root, child) && !maven(&root, "<artifactId>app</artifactId>"));
        let managed = format!("<dependencyManagement>{deps}</dependencyManagement>");
        assert!(!maven(
            &format!("<artifactId>root</artifactId>{managed}"),
            child
        ));
    }

    #[test]
    fn other_file_is_no_module() {
        assert_eq!(module("p/app/README.md", ""), None);
    }
}
