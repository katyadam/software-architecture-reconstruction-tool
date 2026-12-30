//! What Go functions send that no code can call, through the whole pipeline.

use extractor_runtime::pipeline::{build_project_ir, collect_files, collect_syntactic_records};

const SEND: &str =
    "package main\n\nimport \"net/http\"\n\nfunc send() { http.Get(\"http://beta/items\") }\n";

/// The number of calls of a package with [`SEND`] and a file `name` that calls it.
fn sent(name: &str) -> usize {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("a.go"), SEND).expect("writes");
    let caller = "package main\n\nfunc Run() { send() }\n";
    std::fs::write(dir.path().join(name), caller).expect("writes");
    let paths = collect_files(dir.path()).expect("walks");
    let records = collect_syntactic_records(paths, false).expect("extracts");
    let files = build_project_ir(records).files;
    files.iter().map(|file| file.raw_restcalls.len()).sum()
}

#[test]
fn files_that_name_a_function() {
    // The last two have no record of their code.
    for (name, count) in [("a_test.go", 0), ("b.go", 1), ("b.pb.go", 1), ("b.s", 1)] {
        assert_eq!(sent(name), count, "{name}");
    }
}
