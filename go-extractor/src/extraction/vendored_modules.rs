//! Third-party Go code that `go mod vendor` copied into the project.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::{grpc_definitions::GENERATED_SUFFIX, module_imports::module_path};

/// Hosts where the second part of a module path names the publisher. On any other host all
/// modules have one publisher, so an unlisted shared host only costs run time.
const SHARED_HOSTS: [&str; 3] = ["github.com", "gitlab.com", "bitbucket.org"];

/// The Go files among `paths` that lie in a third-party module of a `vendor/modules.txt`.
/// Generated gRPC files stay: they are not parsed, and they tell the proto names of services.
pub(crate) fn third_party(
    paths: &[PathBuf],
    read: &dyn Fn(&Path) -> Option<String>,
) -> Vec<PathBuf> {
    let lists = paths.iter().filter(|p| p.ends_with("vendor/modules.txt"));
    // By directory, the paths of the module and of its replacements. A list can repeat a module.
    let mut vendored = HashMap::<PathBuf, Vec<String>>::new();
    let modules = lists.filter_map(|list| vendored_modules(list, read));
    for (dir, paths) in modules.flatten() {
        vendored.entry(dir).or_default().extend(paths);
    }
    if vendored.is_empty() {
        return Vec::new();
    }
    let module_of = |path: &Path| path.ancestors().find_map(|dir| vendored.get(dir));
    let own: HashSet<String> = paths
        .iter()
        .filter(|path| path.ends_with("go.mod") && module_of(path).is_none())
        .filter_map(|path| Some(publisher(&module_path(&read(path)?)?)))
        .collect();
    // A replacement by a local directory is code of the project.
    let is_own = |path: &String| path.starts_with(['.', '/']) || own.contains(&publisher(path));
    let is_source = |path: &str| path.ends_with(".go") && !path.ends_with(GENERATED_SUFFIX);
    paths
        .iter()
        .filter(|path| is_source(&path.to_string_lossy()))
        .filter(|path| module_of(path).is_some_and(|module| !module.iter().any(is_own)))
        .cloned()
        .collect()
}

/// The modules in `list`, a `vendor/modules.txt`. `None` if the `go.mod` beside `vendor` names
/// no publisher (`module shop`): then own modules are not known.
fn vendored_modules(
    list: &Path,
    read: &dyn Fn(&Path) -> Option<String>,
) -> Option<Vec<(PathBuf, Vec<String>)>> {
    let vendor = list.parent()?;
    let module = module_path(&read(&vendor.with_file_name("go.mod"))?)?;
    if !publisher(&module).contains('.') {
        return None;
    }
    let list = read(list)?;
    // `# <path> <version>` or `# <path> <version> => <path> <version>`
    let modules = list.lines().filter_map(|line| line.strip_prefix("# "));
    let paths = modules.map(|module| {
        let sides = module.split("=>");
        let paths = sides.filter_map(|side| side.split_whitespace().next());
        paths.map(str::to_string).collect::<Vec<_>>()
    });
    let by_directory = paths.filter_map(|paths| Some((vendor.join(paths.first()?), paths)));
    Some(by_directory.collect())
}

/// The start of a module path that names who publishes it: `acme.io`, `github.com/acme`.
fn publisher(module: &str) -> String {
    let host = module.split('/').next().unwrap_or(module);
    let parts = 1 + usize::from(SHARED_HOSTS.contains(&host));
    let name: Vec<&str> = module.split('/').take(parts).collect();
    name.join("/").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is skipped of a project with these files.
    fn skipped(files: &[(&str, &str)]) -> Vec<String> {
        let paths: Vec<_> = files.iter().map(|(path, _)| PathBuf::from(path)).collect();
        let read = |path: &Path| {
            let found = files.iter().find(|(at, _)| Path::new(at) == path);
            found.map(|(_, text)| text.to_string())
        };
        let skipped = third_party(&paths, &read);
        skipped.iter().map(|p| p.display().to_string()).collect()
    }

    const LIST: &str = "# github.com/lib/mq v1.0.0\n## explicit; go 1.18\ngithub.com/lib/mq\n\
        # github.com/acme/shared v1.0.0\n# github.com/lib/mq/kit v0.0.0 => ..\n\
        # github.com/lib/fork v1.0.0 => github.com/Acme/fork v1.0.1\n\
        # github.com/lib/stubs v1.0.0 => github.com/fork/stubs v1.0.1\n\
        # github.com/lib/mq/kit v0.9.0 => github.com/fork/kit v0.9.1\n";
    const FILES: [(&str, &str); 10] = [
        ("p/go.mod", "module github.com/acme/shop\n"),
        ("p/main.go", ""),
        ("p/vendor/modules.txt", LIST),
        ("p/vendor/by_hand/a.go", ""),
        ("p/vendor/github.com/acme/shared/bus.go", ""),
        ("p/vendor/github.com/lib/fork/bus.go", ""),
        ("p/vendor/github.com/lib/mq/README.md", ""),
        ("p/vendor/github.com/lib/mq/in/mq.go", ""),
        ("p/vendor/github.com/lib/mq/kit/kit.go", ""),
        ("p/vendor/github.com/lib/stubs/a.pb.go", ""),
    ];

    #[test]
    fn skips_only_listed_modules_of_other_publishers() {
        assert_eq!(skipped(&FILES), ["p/vendor/github.com/lib/mq/in/mq.go"]);
    }

    #[test]
    fn any_module_of_the_project_names_a_publisher() {
        let mut files = FILES.to_vec();
        files.push(("tools/go.mod", "module github.com/lib/tools\n"));
        assert!(skipped(&files).is_empty());
    }

    #[test]
    fn module_without_a_publisher_skips_nothing() {
        let mut files = FILES;
        files[0].1 = "module shop\n";
        assert!(skipped(&files).is_empty());
    }

    #[test]
    fn vendor_without_a_module_list_stays() {
        let files: Vec<_> = FILES
            .into_iter()
            .filter(|(_, text)| *text != LIST)
            .collect();
        assert!(skipped(&files).is_empty());
        let service = [
            ("vendor/go.mod", "module github.com/acme/vendor\n"),
            ("vendor/modules.txt", "orders\nbilling\n"),
            ("vendor/main.go", ""),
            ("internal/vendor/v.go", ""),
        ];
        assert!(skipped(&service).is_empty());
    }

    #[test]
    fn publisher_is_the_host_unless_many_share_it() {
        assert_eq!(publisher("github.com/Acme/shop/v2"), "github.com/acme");
        assert_eq!(publisher("git.acme.io/team/shop"), "git.acme.io");
        assert_eq!(publisher("shop"), "shop");
    }
}
