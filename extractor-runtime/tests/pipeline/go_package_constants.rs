//! Values that a Go file reads from its package or from an imported one (#180).
use std::collections::HashMap;
use std::path::Path;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use models::ir::evaluted::EvaluatedIR;

fn extract(root: &Path, files: &[(&str, &str)], external: &[(&str, &str)]) -> EvaluatedIR {
    let records = files.iter().filter_map(|(path, code)| {
        let path = root.join(path);
        dispatch_syntactic(code, path.to_str()?).expect("Go parses")
    });
    let external = external.iter().map(|(k, v)| (k.to_string(), v.to_string()));
    evaluate(
        &build_project_ir(records.collect()),
        &external.collect(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    )
}

/// Target of the only call in `a/main.go`, whose function has the given parameters and body.
fn call(parameters: &str, body: &str, others: &[(&str, &str)]) -> String {
    let root = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(root.path().join("a")).expect("mkdir");
    std::fs::write(root.path().join("a/go.mod"), "module x.y/a\n").expect("write");
    let main = format!(
        "package main\n\nimport (\n\t\"net/http\"\n\t\"x.y/a/conf\"\n)\n\nfunc load({parameters}) {{\n{body}\n}}\n"
    );
    // The decoy comes first: the project-wide map keeps the first value.
    let decoy =
        "package lib\n\nconst baseURL = \"http://decoy\"\nconst BASE_URL = \"http://decoy\"\n";
    let mut files = vec![("0lib/conf.go", decoy), ("a/main.go", main.as_str())];
    files.extend(others);
    let ir = extract(root.path(), &files, &[]);
    assert_eq!(ir.restcalls.len(), 1, "{body}");
    ir.restcalls[0].target_uri.clone()
}

/// `call` with the URL inline and in a local variable, which must agree.
fn target(name: &str, others: &[(&str, &str)]) -> String {
    let inline = call("", &format!("\thttp.Get({name} + \"/x\")"), others);
    let local = format!("\turl := {name} + \"/x\"\n\thttp.Get(url)");
    assert_eq!(call("", &local, others), inline, "{name}");
    inline
}

#[test]
fn constant_of_another_file_of_the_package() {
    for (name, declaration) in [
        ("BASE_URL", "const BASE_URL = \"http://b\""),
        ("baseURL", "const baseURL = \"http://b\""),
        ("baseURL", "const baseURL string = \"http://b\""),
        ("baseURL", "const (\n\tn = 1\n\tbaseURL = \"http://b\"\n)"),
        ("baseURL", "var baseURL = \"http://b\""),
        ("baseURL", "var (\n\tn = 1\n\tbaseURL = \"http://b\"\n)"),
    ] {
        let conf = format!("package main\n\n{declaration}\n");
        assert_eq!(
            target(name, &[("a/conf.go", &conf)]),
            "http://b/x",
            "{declaration}"
        );
    }
}

#[test]
fn constant_of_another_package_is_no_value() {
    assert_eq!(target("BASE_URL", &[]), "BASE_URL/x");
    assert_eq!(target("baseURL", &[]), "baseURL/x");
    // The external test package of the same directory, and a test file of the package.
    for package in ["main_test", "main"] {
        let test = format!("package {package}\n\nconst baseURL = \"http://t\"\n");
        assert_eq!(target("baseURL", &[("a/a_test.go", &test)]), "baseURL/x");
    }
}

#[test]
fn constant_built_from_constants_of_other_files() {
    let files = [
        (
            "a/a.go",
            "package main\n\nimport \"x.y/a/conf\"\n\nconst baseURL = \"http://\" + host + conf.Port\n",
        ),
        ("a/b.go", "package main\n\nconst host = prefix + \"b\"\n"),
        ("a/c.go", "package main\n\nconst prefix = \"svc-\"\n"),
        ("a/conf/c.go", "package conf\n\nconst Port = \":80\"\n"),
    ];
    assert_eq!(target("baseURL", &files), "http://svc-b:80/x");
}

#[test]
fn constant_of_an_imported_package() {
    let conf = (
        "a/conf/c.go",
        "package conf\n\nconst BaseURL = \"http://b\"\n",
    );
    let other = (
        "a/other/c.go",
        "package other\n\nconst BaseURL = \"http://o\"\n",
    );
    assert_eq!(target("conf.BaseURL", &[conf, other]), "http://b/x");
    // A field with the constant's name, and a parameter with the package's.
    let field = "\t_ = conf.BaseURL\n\thttp.Get(c.BaseURL + \"/x\")";
    assert_eq!(call("c Settings", field, &[conf]), "c.BaseURL/x");
    let hidden = "\thttp.Get(conf.BaseURL + \"/x\")";
    assert_eq!(call("conf Settings", hidden, &[conf]), "conf.BaseURL/x");
}

#[test]
fn different_values_under_build_tags_are_no_value() {
    let linux = (
        "a/c_linux.go",
        "package main\n\nconst baseURL = \"http://b\"\n",
    );
    let windows = |host: &str| format!("package main\n\nconst baseURL = \"http://{host}\"\n");
    assert_eq!(
        target("baseURL", &[linux, ("a/c_windows.go", &windows("w"))]),
        "baseURL/x"
    );
    assert_eq!(
        target("baseURL", &[linux, ("a/c_windows.go", &windows("b"))]),
        "http://b/x"
    );
}

#[test]
fn changed_variable_is_no_value() {
    let conf = |code: &str| format!("package main\n\nvar baseURL = \"http://b\"\n\n{code}\n");
    for change in [
        "func init() { baseURL = other() }",
        "func init() { baseURL = baseURL + \".x\" }",
        "func init() { flag.StringVar(&baseURL, \"u\", \"\", \"\") }",
    ] {
        let conf = conf(change);
        assert_eq!(
            target("baseURL", &[("a/conf.go", &conf)]),
            "baseURL/x",
            "{change}"
        );
    }
    let test = "package main\n\nfunc init() { baseURL = \"http://t\" }\n";
    let files = [("a/conf.go", &*conf("")), ("a/a_test.go", test)];
    assert_eq!(target("baseURL", &files), "http://b/x");
    // Changed through the import.
    let package = (
        "a/conf/c.go",
        "package conf\n\nvar BaseURL = \"http://b\"\n",
    );
    let main = "\tconf.BaseURL = other()\n\thttp.Get(conf.BaseURL + \"/x\")";
    assert!(!call("", main, &[package]).contains("http://b"));
}

#[test]
fn local_name_hides_the_constant() {
    let conf = [(
        "a/conf.go",
        "package main\n\nconst baseURL = \"http://b\"\n",
    )];
    let get = "\n\thttp.Get(baseURL + \"/x\")";
    for declaration in [
        "baseURL := \"http://l\"",
        "var baseURL = \"http://l\"",
        "const baseURL = \"http://l\"",
    ] {
        assert_eq!(
            call("", &format!("\t{declaration}{get}"), &conf),
            "http://l/x"
        );
    }
    assert_eq!(call("baseURL string", get, &conf), "baseURL/x");
    let range = format!("\tfor _, baseURL := range all() {{{get}\n\t}}");
    assert!(!call("", &range, &conf).contains("http://b"));
    for declaration in ["n, baseURL := parse()", "var baseURL string"] {
        assert_eq!(
            call("", &format!("\t{declaration}{get}"), &conf),
            "baseURL/x"
        );
    }
}

#[test]
fn constant_that_names_a_setting_does_not_replace_its_value() {
    let files = [
        (
            "0lib/c.go",
            "package lib\n\nconst ORDER_URL = \"ORDER_URL\"\n",
        ),
        (
            "a/main.go",
            "package main\n\nimport \"net/http\"\n\nfunc load() {\n\thttp.Get(os.Getenv(\"ORDER_URL\") + \"/x\")\n}\n",
        ),
    ];
    let ir = extract(Path::new("p"), &files, &[("ORDER_URL", "http://orders")]);
    assert_eq!(ir.restcalls[0].target_uri, "http://orders/x");
}

#[test]
fn routes_and_topics_use_the_constants_of_the_package() {
    let files = [
        (
            "a/main.go",
            "package main\n\nimport (\n\t\"net/http\"\n\t\"github.com/segmentio/kafka-go\"\n)\n\nfunc main() {\n\thttp.HandleFunc(itemsRoute, items)\n\tkafka.NewReader(kafka.ReaderConfig{Topic: orderTopic})\n}\n",
        ),
        (
            "a/names.go",
            "package main\n\nconst itemsRoute = \"GET /items\"\nconst orderTopic = \"orders\"\n",
        ),
    ];
    let ir = extract(Path::new("p"), &files, &[]);
    assert_eq!(ir.endpoints[0].uri, "/items");
    assert_eq!(ir.message_edges[0].destination, "orders");
}

#[test]
fn hidden_names_of_other_forms() {
    let conf = [(
        "a/conf.go",
        "package main\n\nconst baseURL = \"http://b\"\n",
    )];
    let get = "http.Get(baseURL + \"/x\")";
    let select = format!("\tselect {{\n\tcase baseURL := <-urls:\n\t\t{get}\n\t}}");
    assert!(!call("", &select, &conf).contains("http://b"));
    let pair = format!("\tconst host, baseURL = \"h\", \"http://l\"\n\t{get}");
    assert_eq!(call("", &pair, &conf), "http://l/x");
    let built = "\tvar url = baseURL + \"/x\"\n\thttp.Get(url)";
    assert_eq!(call("baseURL string", built, &conf), "baseURL/x");
}

#[test]
fn package_named_unlike_its_directory() {
    let root = tempfile::tempdir().expect("tempdir");
    std::fs::write(root.path().join("go.mod"), "module x.y\n").expect("write");
    let files = [
        (
            "go-conf/c.go",
            "package conf\n\nconst BaseURL = \"http://b\"\n",
        ),
        (
            "main.go",
            "package main\n\nimport (\n\t\"net/http\"\n\t\"x.y/go-conf\"\n)\n\nfunc load() {\n\thttp.Get(conf.BaseURL + \"/x\")\n}\n",
        ),
    ];
    let ir = extract(root.path(), &files, &[]);
    assert_eq!(ir.restcalls[0].target_uri, "http://b/x");
}

#[test]
fn values_the_extractor_cannot_evaluate_keep_their_constants() {
    let trim = "\thttp.Get(strings.TrimSuffix(BASE_URL, \"/\") + \"/x\")";
    let conf = (
        "a/conf.go",
        "package main\n\nconst BASE_URL = \"http://b/\"\n",
    );
    assert!(call("", trim, &[conf]).contains("http://b/"));
    let address = "package main\n\nvar BASE_URL = os.Getenv(\"HOST\") + \":8080\"\n";
    assert_eq!(target("BASE_URL", &[("a/conf.go", address)]), "HOST:8080/x");
    // A grouped variable without a value keeps its name.
    let group = "package main\n\nvar (\n\tbaseURL string\n)\n";
    assert_eq!(target("baseURL", &[("a/conf.go", group)]), "baseURL/x");
}

#[test]
fn route_parameter_hides_the_constant() {
    let main = "package main\n\nimport \"net/http\"\n\nfunc register(path string) {\n\thttp.HandleFunc(path, items)\n}\n";
    let names = "package main\n\nconst path = \"GET /admin\"\n";
    let files = [("a/main.go", main), ("a/names.go", names)];
    assert!(extract(Path::new("p"), &files, &[]).endpoints.is_empty());
}

#[test]
fn one_word_text_is_no_topic_by_itself() {
    let head = "package main\n\nimport \"github.com/segmentio/kafka-go\"\n\n";
    let count = |body: &str, others: &[(&str, &str)]| {
        let main = format!("{head}func run(topic string) {{\n\t{body}\n}}\n");
        let mut files = vec![("a/main.go", main.as_str())];
        files.extend(others);
        extract(Path::new("p"), &files, &[]).message_edges.len()
    };
    let names = (
        "a/names.go",
        "package main\n\nconst topic = \"orders\"\nconst Orders = \"orders\"\n",
    );
    assert_eq!(count("strings.NewReader(\"hello\")", &[]), 0);
    assert_eq!(
        count("text := \"hello\"\n\tstrings.NewReader(text)", &[]),
        0
    );
    assert_eq!(
        count(
            "kafka.NewReader(kafka.ReaderConfig{GroupID: \"billing\", GroupTopics: all})",
            &[]
        ),
        0
    );
    assert_eq!(count("c.Subscribe(topic, nil)", &[names]), 0);
    assert_eq!(count("c.Subscribe(Orders, nil)", &[names]), 1);
}
