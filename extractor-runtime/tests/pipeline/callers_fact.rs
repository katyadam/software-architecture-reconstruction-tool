//! `callers` fact on IR built by the real Java, Python and Go extractors.

use std::collections::{BTreeMap, HashMap};

use extractor_runtime::pipeline::build_project_ir;
use extractor_runtime::pipeline::facts::{Action, Explored, FactCtx, Subject, fetch};
use go_extractor::extraction::extract_syntactic as go_extract;
use java_extractor::extraction::extract_syntactic as java_extract;
use models::ConfigurationData;
use models::ir::syntax::FileRecord;
use python_extractor::extraction::parse::extract_syntactic as python_extract;

type Extract = fn(&str, &str) -> Option<FileRecord>;

/// Writes `files` under one temp dir (the fact reads caller bodies from
/// source), extracts them, and fetches `callers` for the first REST call.
fn callers(files: &[(&str, &str)], extract: Extract) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let records = files
        .iter()
        .map(|(name, code)| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(&path, code).expect("write source");
            extract(code, &path.to_string_lossy()).expect("extract")
        })
        .collect();
    let ir = build_project_ir(records);
    let origin = ir
        .files
        .iter()
        .find(|f| !f.raw_restcalls.is_empty())
        .expect("rest call file");
    let subject = Subject::rest_call(&origin.raw_restcalls[0], &BTreeMap::new(), &ir);
    let config = ConfigurationData {
        service_descriptions: vec![],
    };
    let constants = HashMap::new();
    let service_dir = dir.path().to_string_lossy().into_owned();
    let ctx = FactCtx {
        project_ir: &ir,
        config: &config,
        external_constants: &constants,
        subject: &subject,
        origin,
        service_dir: &service_dir,
    };
    fetch(
        &ctx,
        &Action::Callers,
        &mut Explored::new(&origin.file_path),
    )
    .1
}

const JAVA: Extract = |c, p| java_extract(c, p).ok();

#[test]
fn java_same_class_caller_shows_its_body() {
    let code = r#"
package w;
public class PollThread extends Thread {
    private RestTemplate restTemplate;
    public void run() {
        String service_url = getServiceUrl("ts-preserve-service");
        Response r = doPreserve(service_url, null);
    }
    private String getServiceUrl(String serviceName) { return "http://" + serviceName; }
    private Response doPreserve(String url, HttpEntity requestParam) {
        return restTemplate.exchange(url + "/api/v1/contactservice/preserve", HttpMethod.POST, requestParam, Response.class);
    }
}
"#;
    let fact = callers(&[("PollThread.java", code)], JAVA);
    assert!(
        fact.contains("in void run(): doPreserve(service_url, null)"),
        "{fact}"
    );
    assert!(
        fact.contains(r#"getServiceUrl("ts-preserve-service")"#),
        "{fact}"
    );
}

#[test]
fn python_self_caller_shows_its_body() {
    let code = r#"
import requests

class Client:
    def fetch_case(self, url):
        return requests.get(url + "/cases")

    def run(self):
        base = settings.mds_url
        return self.fetch_case(base)
"#;
    let fact = callers(&[("client.py", code)], |c, p| python_extract(c, p).ok());
    assert!(fact.contains("self.fetch_case(base)"), "{fact}");
    assert!(fact.contains("base = settings.mds_url"), "{fact}");
}

const ORDER_SERVICE: &str = r#"
package shop.service;
import org.springframework.web.client.RestTemplate;
public class OrderService {
    private RestTemplate restTemplate;
    public String create(String order) {
        return restTemplate.exchange("http://ts-order-service/api/v1/orders", HttpMethod.POST, order, String.class);
    }
}
"#;

/// A caller of `OrderService.create` in `package`, with `imports`.
fn order_controller(package: &str, imports: &str) -> String {
    format!(
        r#"
package {package};
{imports}
public class OrderController {{
    private OrderService orderService;
    public String post(String o) {{
        String checked = o.trim();
        return orderService.create(checked);
    }}
}}
"#
    )
}

/// Java sees its own package without imports: a caller in the same directory counts.
#[test]
fn java_same_package_caller_is_kept() {
    let controller = order_controller("shop.service", "");
    let fact = callers(
        &[
            ("shop/service/OrderService.java", ORDER_SERVICE),
            ("shop/service/OrderController.java", &controller),
        ],
        JAVA,
    );
    assert!(fact.contains("orderService.create(checked)"), "{fact}");
    assert!(fact.contains("String checked = o.trim();"), "{fact}");
}

/// `import shop.service.*;` resolves to no file; it is matched on its package.
#[test]
fn java_wildcard_importer_is_kept() {
    let controller = order_controller("shop.controller", "import shop.service.*;");
    let fact = callers(
        &[
            ("shop/service/OrderService.java", ORDER_SERVICE),
            ("shop/controller/OrderController.java", &controller),
        ],
        JAVA,
    );
    assert!(fact.contains("orderService.create(checked)"), "{fact}");
}

/// Go imports a package path, not a file: an importer in another directory counts.
#[test]
fn go_caller_in_another_package_is_kept() {
    let nacos = r#"package discovery

import "net/http"

type Registrar struct{ addr string }

func (r *Registrar) Register(ctx string) {
    http.Get(r.addr + "/nacos/v1/ns/instance")
}
"#;
    let main = r#"package main

import "example.com/svc/internal/discovery"

func main() {
    reg := &discovery.Registrar{}
    reg.Register("ctx")
}
"#;
    let fact = callers(
        &[
            ("internal/discovery/nacos.go", nacos),
            ("cmd/server/main.go", main),
        ],
        |c, p| go_extract(c, p).ok(),
    );
    assert!(fact.contains("reg.Register"), "{fact}");
}
