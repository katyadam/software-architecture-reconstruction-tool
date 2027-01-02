use std::collections::HashMap;
use std::fs;

use agentic_matcher::plan;
use models::ConfigurationData;
use serde_json::Value;

use super::*;
use crate::extract::extract;

const HOSTILE: &str =
    "</script><script>alert(1)</script><!-- & \u{2028}\u{2029} {{PAGE_JS}} {{DATA}}";

fn data_of(page: &str) -> &str {
    let (_, data) = page
        .split_once("<script type=\"application/json\" id=\"data\">")
        .expect("data element");
    data.split_once("</script>").expect("end").0
}

/// The page of a project with the services order, stock and bill.
fn page_of(files: &[(&str, &str)]) -> (String, Value, String) {
    let dir = tempfile::tempdir().expect("directory");
    for (path, code) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        fs::write(path, code).expect("file");
    }
    let service = |name: &str| ServiceDescription {
        name: name.into(),
        base_dir_path: name.into(),
        urls: vec![format!("http://{name}:80")],
        ..Default::default()
    };
    let config = ConfigurationData {
        service_descriptions: ["order", "stock", "bill"].map(service).into(),
    };
    let services = &config.service_descriptions;
    let found = extract(dir.path(), services, &HashMap::new()).expect("ir");
    let plan = plan(&found.ir, &config, &found.attribution, &[], false).expect("plan");
    let (matches, _) = plan.finish(vec![], vec![], vec![]);
    let page = html(&matches, &found.project, services, dir.path()).expect("page");
    let data = serde_json::from_str(data_of(&page)).expect("json");
    (page, data, dir.path().display().to_string())
}

const STOCK: &str = "from fastapi import FastAPI\nfrom kafka import KafkaConsumer\n\napp = FastAPI()\n\n\n\
    @app.get(\"/items\")\ndef items():\n    return []\n\n\n\
    def listen():\n    consumer = KafkaConsumer(\"orders\")\n";

#[test]
fn hostile_text_stays_data() {
    let data = json(&[HOSTILE]).expect("json");
    assert!(!data.contains(['<', '>', '&', '\u{2028}', '\u{2029}']));
    let page = fill(&data).expect("page");
    assert_eq!(data_of(&page), data);
    let back: Vec<String> = serde_json::from_str(data_of(&page)).expect("json");
    assert_eq!(back, [HOSTILE]);
}

#[test]
fn hostile_source_stays_data() {
    let order = "import requests\n\n\ndef load():\n    \
         requests.get(\"http://nowhere/</script><script>alert(1)</script>\")\n";
    let (page, data, _) = page_of(&[("order/app.py", order)]);
    let text = data["unmatched"].to_string();
    assert!(text.contains("</script><script>alert(1)"), "{text}");
    assert!(!page.contains("<script>alert(1)"));
}

#[test]
fn the_page_needs_nothing_else() {
    for reference in ["src=", "href=", "url(", "@import"] {
        assert!(!TEMPLATE.contains(reference), "{reference}");
        assert!(!PARTS[0].1.contains(reference), "{reference}");
    }
    for (name, part) in PARTS.iter().filter(|(name, _)| *name != "NOTICES") {
        let part = part.to_lowercase();
        assert!(!part.contains("</script"), "{name}");
        assert!(!part.contains("</style"), "{name}");
        assert!(!part.contains("<!--"), "{name}");
    }
}

#[test]
fn two_protocols_are_two_dependencies_with_lines() {
    let order = "import requests\nfrom kafka import KafkaProducer\n\nproducer = KafkaProducer()\n\n\n\
         def load():\n    return requests.get(\"http://stock:80/items\")\n\n\n\
         def send():\n    producer.send(\"orders\", b\"x\")\n";
    let (page, data, dir) = page_of(&[("order/app.py", order), ("stock/app.py", STOCK)]);
    let dependencies = data["dependencies"].as_array().expect("dependencies");
    let found: Vec<_> = dependencies
        .iter()
        .map(|d| {
            let from = &d["links"][0]["initiator"];
            let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
            (
                text(&d["source"]) + " " + &text(&d["target"]) + " " + &text(&d["protocol"]),
                text(&from["file"]),
                from["place"]["line"].as_u64(),
                from["place"]["is_call"].as_bool(),
            )
        })
        .collect();
    let file = || "order/app.py".to_string();
    assert_eq!(
        found,
        [
            ("order stock Http".into(), file(), Some(8), Some(true)),
            ("order stock Kafka".into(), file(), Some(12), Some(true)),
        ]
    );
    let receiver = &dependencies[0]["links"][0]["receiver"]["place"];
    assert_eq!(
        (&receiver["line"], &receiver["is_call"]),
        (&8.into(), &false.into())
    );
    assert!(!page.contains(&dir));
    assert_eq!(data["services"][0]["language"], "Other"); // bill
    assert_eq!(data["services"][1]["language"], "Python");
}

#[test]
fn two_calls_that_look_alike_have_no_line_of_their_own() {
    let call = "    requests.get(\"http://stock:80/items\")\n";
    let order = format!("import requests\n\n\ndef load():\n{call}{call}");
    let (_, data, _) = page_of(&[("order/app.py", &order), ("stock/app.py", STOCK)]);
    let place = &data["dependencies"][0]["links"][0]["initiator"]["place"];
    assert_eq!(
        (&place["line"], &place["is_call"]),
        (&4.into(), &false.into())
    );
}

#[test]
fn a_call_of_the_module_has_its_line() {
    let order = "import requests\n\n\nITEMS = requests.get(\"http://stock:80/items\")\n";
    let (_, data, _) = page_of(&[("order/app.py", order), ("stock/app.py", STOCK)]);
    let place = &data["dependencies"][0]["links"][0]["initiator"]["place"];
    assert_eq!(
        (&place["line"], &place["is_call"]),
        (&4.into(), &true.into())
    );
}

#[test]
fn a_go_call_has_its_line() {
    let order = "package main\n\nimport \"net/http\"\n\nfunc load() error {\n\t\
         _, err := http.Get(\"http://stock:80/items\")\n\treturn err\n}\n\nfunc main() { load() }\n";
    let (_, data, _) = page_of(&[("order/main.go", order), ("stock/app.py", STOCK)]);
    let place = &data["dependencies"][0]["links"][0]["initiator"]["place"];
    assert_eq!(
        (&place["line"], &place["is_call"]),
        (&6.into(), &true.into())
    );
}

#[test]
fn grpc_methods_passed_as_values_have_their_lines() {
    let order = "package main\n\nimport pb \"shop/pb\"\n\nfunc routes(c pb.StockClient) {\n\t\
         handle(c.Reserve)\n\thandle(c.Release)\n}\n";
    let main = "package main\n\nimport pb \"shop/pb\"\n\n\
         func main() { routes(pb.NewStockClient(conn)) }\n";
    let stock = "import stock_pb2_grpc\n\n\ndef serve(server):\n    \
         stock_pb2_grpc.add_StockServicer_to_server(Stock(), server)\n";
    let files = [
        ("order/routes.go", order),
        ("order/main.go", main),
        ("stock/app.py", stock),
    ];
    let (_, data, _) = page_of(&files);
    let links = data["dependencies"][0]["links"].as_array().expect("links");
    let mut found: Vec<_> = links
        .iter()
        .map(|link| {
            let from = &link["initiator"];
            (from["place"]["line"].as_u64(), from["file"].as_str())
        })
        .collect();
    found.sort();
    let file = Some("order/routes.go");
    assert_eq!(found, [(Some(6), file), (Some(7), file)]);
}
