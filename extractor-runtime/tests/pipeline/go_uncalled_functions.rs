//! What Go functions send that no code can call, through the whole pipeline.

use extractor_runtime::pipeline::{build_project_ir, collect_files, collect_syntactic_records};
use models::ir::project::TypedFileRecord;

const SEND: &str = "func send() { http.Get(\"http://beta/items\") }\n";

/// The records of a project with `files`, on disk.
fn project(files: &[(&str, &str)]) -> Vec<TypedFileRecord> {
    let dir = tempfile::tempdir().expect("tempdir");
    for (name, body) in files {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("makes");
        let code = format!("package main\n\nimport \"net/http\"\n\n{body}\n");
        std::fs::write(path, code).expect("writes");
    }
    let paths = collect_files(dir.path()).expect("walks");
    build_project_ir(collect_syntactic_records(paths, false).expect("extracts")).files
}

/// The number of calls that a project sends.
fn sent(files: &[(&str, &str)]) -> usize {
    let files = project(files);
    files.iter().map(|file| file.raw_restcalls.len()).sum()
}

#[test]
fn functions_that_no_code_calls() {
    for other in [
        "",
        "// send()\nvar x = \"send\"",
        "func a() { send() }",
        "func a() { b() }\nfunc b() { send() }",
        "func a() { send(); b() }\nfunc b() { a() }",
        "func a() { send := 1; _ = send }",
    ] {
        assert_eq!(sent(&[("a.go", SEND), ("b.go", other)]), 0, "{other}");
    }
    let itself = SEND.replace("send() {", "send() { send();");
    let method = SEND.replace("send", "(t T) send");
    assert_eq!(sent(&[("a.go", &itself), ("c/c.go", &method)]), 0);
    for path in ["b/b.go", "a_test.go"] {
        let main = (path, "func main() { send() }");
        assert_eq!(sent(&[("a.go", SEND), main]), 0, "{path}");
    }
}

#[test]
fn functions_that_code_can_call() {
    for other in [
        "func main() { send() }",
        "func init() { go send() }",
        "func Run() { defer send() }",
        "func main() { a() }\nfunc a() { b(); a() }\nfunc b() { send() }",
        "var x = send",
        "func main() { http.HandleFunc(\"/\", t.send) }",
        "type s interface { send() }",
        "type s struct { send int }",
        "func main() { use(T{send: 1}) }",
        "func (o O) send() {}",
        "func main() { a[int]() }\nfunc a[T any]() { send() }",
        "func main() { x := := send }",
    ] {
        assert_eq!(sent(&[("a.go", SEND), ("b.go", other)]), 1, "{other}");
    }
    for name in ["Send", "main", "init"] {
        assert_eq!(sent(&[("a.go", &SEND.replace("send", name))]), 1, "{name}");
    }
}

#[test]
fn functions_that_other_files_name() {
    let run = "func Run() { send() }";
    let linked = "//go:linkname other example.com/a.send\nfunc other()";
    // The generated file and the assembly have no record of their code.
    for (path, body) in [("b.pb.go", run), ("b.s", run), ("b/b.go", linked)] {
        assert_eq!(sent(&[("a.go", SEND), (path, body)]), 1, "{path}");
    }
    assert_eq!(sent(&[("a.go", &format!("//export other\n{SEND}"))]), 1);
}

#[test]
fn a_package_that_is_not_on_disk_is_unknown() {
    let code = format!("package main\n\nimport \"net/http\"\n\n{SEND}");
    // The tests run in a directory with `src`.
    for path in ["no/such/a.go", "src/a.go"] {
        let record = go_extractor::extraction::extract_syntactic(&code, path);
        let files = build_project_ir(vec![record.expect("parses")]).files;
        assert_eq!(files[0].raw_restcalls.len(), 1, "{path}");
    }
}

#[test]
fn calls_and_receivers_of_dead_functions() {
    let code = "func dead(ch *amqp.Channel) {\n\temit(ch, \"old\")\n\tBind(ch, \"q\")\n\tch.Publish(\"x\", \"k\", false, false, nil)\n}\n\n\
                func Bind(ch *amqp.Channel, q string) { ch.QueueBind(q, \"k\", \"x\", false, nil) }\n\n\
                func Emit(ch *amqp.Channel) { emit(ch, \"new\") }\n\n\
                func emit(ch *amqp.Channel, x string) { publish(ch, x) }\n\n\
                func publish(ch *amqp.Channel, x string) { ch.Publish(x, \"k\", false, false, nil) }";
    let import = "import amqp \"github.com/streadway/amqp\"\n\n";
    let files = project(&[("a.go", &format!("{import}{code}"))]);
    let edges = files[0].raw_message_edges.iter();
    let edges = edges.map(|e| (format!("{:?}", e.role), e.function_name.contains("dead")));
    let want = [
        ("Binding".to_string(), false),
        ("Producer".to_string(), false),
    ];
    assert_eq!(edges.collect::<Vec<_>>(), want);
    let calls = files[0].call_statements.iter();
    let names = calls.map(|c| c.metadata.function_name.as_str());
    let want = [
        "Bind",
        "ch.Publish",
        "ch.QueueBind",
        "emit",
        "publish",
        "ch.Publish",
    ];
    assert_eq!(names.collect::<Vec<_>>(), want);
}

#[test]
fn long_chains_end() {
    let calls = (0..500).map(|i| format!("func f{i}() {{ f{}(); f0() }}\n", i + 1));
    let chain = calls.collect::<String>().replace("f500", "send");
    let dead = format!("{chain}{SEND}");
    assert_eq!(sent(&[("a.go", &dead)]), 0);
    assert_eq!(
        sent(&[("a.go", &dead), ("b.go", "func main() { f0() }")]),
        1
    );
}
