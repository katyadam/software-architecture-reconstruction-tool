//! A project in a folder named like one of its services: names below its root decide who owns
//! a file, also a shared one, which belongs to the service that imports it.

use std::{fs, path::Path, process::Command};

const ALPHA: &str = "package main\n\nimport \"shop/pkg/bus\"\n\nfunc main() {\n\tbus.Send()\n}\n";
const BUS: &str = "package bus\n\nimport \"github.com/segmentio/kafka-go\"\n\n\
    func Send() {\n\tw := &kafka.Writer{Topic: \"orders\"}\n\t\
    w.WriteMessages(nil, kafka.Message{Value: nil})\n}\n";
const BETA: &str = "package main\n\nimport \"github.com/segmentio/kafka-go\"\n\n\
    func main() {\n\tr := kafka.NewReader(kafka.ReaderConfig{Topic: \"orders\"})\n\t\
    r.ReadMessage(nil)\n}\n";

/// Message links of a project with these files at `root`; `beta` lies at its base directory.
fn links(root: &str, beta: &str, files: &[(&str, &str)]) -> Vec<(String, String)> {
    let tmp = tempfile::tempdir().expect("tempdir");
    let write = |path: &Path, text: &str| {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    };
    for (path, text) in files {
        write(&tmp.path().join(root).join(path), text);
    }
    let config = serde_json::json!({"service_descriptions": [
        {"name": "alpha", "base_dir_path": "alpha", "urls": []},
        {"name": "beta", "base_dir_path": beta, "urls": []}]});
    write(&tmp.path().join("config.json"), &config.to_string());
    let run = Command::new(env!("CARGO_BIN_EXE_cli"))
        .current_dir(tmp.path())
        .args(["-p", root, "-c", "config.json", "-o", "out"])
        .output()
        .expect("cli runs");
    assert!(run.status.success(), "{root}: {run:?}");
    let sdg = fs::read_to_string(tmp.path().join("out/sdg.json")).expect("sdg.json");
    let sdg: serde_json::Value = serde_json::from_str(&sdg).expect("JSON");
    let links = sdg["message_connections"].as_array().expect("links").iter();
    let name = |link: &serde_json::Value, key: &str| link[key].as_str().unwrap_or("").to_string();
    links
        .map(|l| (name(l, "source_id"), name(l, "target_id")))
        .collect()
}

fn link() -> (String, String) {
    ("alpha".to_string(), "beta".to_string())
}

#[test]
fn the_folder_of_the_project_owns_nothing() {
    let files = [
        ("go.mod", "module shop\n\ngo 1.21\n"),
        ("alpha/main.go", ALPHA),
        ("pkg/bus/bus.go", BUS),
        ("beta/main.go", BETA),
    ];
    for root in ["shop", "alpha", "beta", "beta/shop"] {
        assert_eq!(links(root, "beta", &files), [link()], "{root}");
    }
}

#[test]
fn a_project_that_is_the_service_keeps_its_files() {
    // The project is `alpha`, has a package of its name, and `beta` lies in it.
    let producer = BUS.replace("package bus", "package main");
    let files = [
        ("alpha/p.go", "package alpha\n"),
        ("main.go", &producer),
        ("worker/main.go", BETA),
    ];
    for root in ["alpha", "alpha/"] {
        assert_eq!(links(root, "alpha/worker", &files), [link()], "{root}");
        // `worker` is a directory of the project, too: the project stays the service.
        assert_eq!(links(root, "worker", &files[1..]), [link()], "{root}");
    }
}
