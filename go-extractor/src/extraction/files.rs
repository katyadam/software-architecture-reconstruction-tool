use std::path::Path;

use models::ir::project_root;

const GENERATED_GO_SUFFIXES: &[&str] = &[".pb.go", "_grpc.pb.go", ".pb.gw.go"];
const GENERATED_GO_DIRECTORIES: &[&str] = &["thriftgo"];
const TEST_GO_DIRECTORIES: &[&str] = &["test", "tests", "testfixture", "testfixtures"];
const TEST_GO_SUFFIX: &str = "_test.go";

pub(super) fn is_generated(path: &Path) -> bool {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if GENERATED_GO_SUFFIXES
        .iter()
        .any(|suffix| file_name.ends_with(suffix))
    {
        return true;
    }
    if file_name.ends_with(TEST_GO_SUFFIX) {
        return true;
    }

    let path = path.to_string_lossy();
    let mut directories = project_root::below(&path).split('/');
    directories
        .any(|name| GENERATED_GO_DIRECTORIES.contains(&name) || TEST_GO_DIRECTORIES.contains(&name))
}
