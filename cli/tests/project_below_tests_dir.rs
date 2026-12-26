//! A project checked out below `tests/`: only names below its root mark test code.

use std::{fs, path::Path, process::Command};

const PRODUCER: &str = "package main\n\nimport \"github.com/segmentio/kafka-go\"\n\n\
    func main() {\n\tw := &kafka.Writer{Topic: \"orders\"}\n\t\
    w.WriteMessages(nil, kafka.Message{Value: nil})\n}\n";
const CONSUMER: &str = "package main\n\nimport \"github.com/segmentio/kafka-go\"\n\n\
    func main() {\n\tr := kafka.NewReader(kafka.ReaderConfig{Topic: \"orders\"})\n\t\
    r.ReadMessage(nil)\n}\n";
const CONFIG: &str = r#"{"service_descriptions": [
    {"name": "alpha", "base_dir_path": "alpha", "urls": []},
    {"name": "beta", "base_dir_path": "beta", "urls": []}]}"#;

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

/// Message links that the CLI finds, run in `dir` with `-p root`.
fn links(dir: &Path, root: &str, top: &Path) -> usize {
    write(&top.join("config.json"), CONFIG);
    let out = top.join("out");
    let run = Command::new(env!("CARGO_BIN_EXE_cli"))
        .current_dir(dir)
        .args(["-p", root, "-c"])
        .arg(top.join("config.json"))
        .arg("-o")
        .arg(&out)
        .output()
        .expect("cli runs");
    assert!(run.status.success(), "{root}: {run:?}");
    let sdg = fs::read_to_string(out.join("sdg.json")).expect("sdg.json");
    let sdg: serde_json::Value = serde_json::from_str(&sdg).expect("JSON");
    sdg["message_connections"].as_array().map_or(0, Vec::len)
}

#[test]
fn every_spelling_of_the_root_gives_the_same_links() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let top = tmp.path();
    let shop = top.join("tests/shop");
    write(&shop.join("alpha/main.go"), PRODUCER);
    write(&shop.join("beta/main.go"), CONSUMER);
    let absolute = shop.to_string_lossy();
    assert_eq!(links(top, &absolute, top), 1);
    assert_eq!(links(top, &format!("{absolute}/"), top), 1);
    assert_eq!(links(&shop, ".", top), 1);
    assert_eq!(links(top, "tests/shop", top), 1);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&shop, top.join("test")).expect("symlink");
        assert_eq!(links(top, "test", top), 1);
    }
}

#[test]
fn test_code_below_the_root_gives_no_link() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let top = tmp.path();
    for root in ["shop", "tests/shop"] {
        write(&top.join(root).join("alpha/tests/main.go"), PRODUCER);
        write(&top.join(root).join("beta/main.go"), CONSUMER);
        assert_eq!(links(top, root, top), 0, "{root}");
    }
}
