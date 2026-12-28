use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use python_extractor::extraction::parse::extract_syntactic as python_extract;

#[test]
fn python_single_file_restcall_with_enum() {
    let code = r#"
class Status(Enum):
    ACTIVE = "active"
    INACTIVE = "inactive"

def fetch_by_status(status: Status):
    url = f"/api/items/{status.value}"
    requests.get(url)
"#;

    let record = python_extract(code, "client.py").expect("Python extraction should succeed");

    let project_ir = build_project_ir(vec![record]);
    let evaluated = evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    );

    assert_eq!(
        evaluated.restcalls.len(),
        2,
        "one restcall per enum variant expected"
    );

    let uris: Vec<&str> = evaluated
        .restcalls
        .iter()
        .map(|r| r.target_uri.as_str())
        .collect();
    assert!(
        uris.contains(&"/api/items/active"),
        "should contain /api/items/active, got: {uris:?}"
    );
    assert!(
        uris.contains(&"/api/items/inactive"),
        "should contain /api/items/inactive, got: {uris:?}"
    );
}

#[test]
fn python_cross_file_constant_injection_single_quotes() {
    let constants_code = r#"
BASE_URL = '/api/v1'
"#;

    let client_code = r#"
def fetch_items():
    url = BASE_URL + "/items"
    requests.get(url)
"#;

    let constants_record =
        python_extract(constants_code, "constants.py").expect("constants.py should parse");
    let client_record = python_extract(client_code, "client.py").expect("client.py should parse");

    let project_ir = build_project_ir(vec![constants_record, client_record]);
    let evaluated = evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    );

    assert_eq!(
        evaluated.restcalls.len(),
        1,
        "exactly one restcall expected"
    );
    assert_eq!(
        evaluated.restcalls[0].target_uri, "/api/v1/items",
        "single-quoted constant should be stripped and resolved identically"
    );
}

#[test]
fn python_cross_file_constant_injection() {
    let constants_code = r#"
BASE_URL = "/api/v1"
"#;

    let client_code = r#"
def fetch_items():
    url = BASE_URL + "/items"
    requests.get(url)
"#;

    let constants_record =
        python_extract(constants_code, "constants.py").expect("constants.py should parse");
    let client_record = python_extract(client_code, "client.py").expect("client.py should parse");

    let project_ir = build_project_ir(vec![constants_record, client_record]);
    let evaluated = evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    );

    assert_eq!(
        evaluated.restcalls.len(),
        1,
        "exactly one restcall expected"
    );
    assert_eq!(
        evaluated.restcalls[0].target_uri, "/api/v1/items",
        "URI should resolve via cross-file constant injection"
    );
}

#[test]
fn empty_raw_restcalls_produces_no_output() {
    let code = r#"
def helper():
    return "/api/v1"
"#;

    let project_ir = build_project_ir(vec![
        python_extract(code, "helper.py").expect("helper.py should parse"),
    ]);
    assert!(
        project_ir.files[0].raw_restcalls.is_empty(),
        "helper.py should have no raw_restcalls, got: {:?}",
        project_ir.files[0].raw_restcalls
    );
    let evaluated = evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    );

    assert_eq!(
        evaluated.restcalls.len(),
        0,
        "no restcalls expected from a file with no raw_restcalls"
    );
}

#[test]
fn callable_collision_local_priority() {
    let global_code = r#"
def get_prefix():
    return "/global"
"#;

    let local_code = r#"
def get_prefix():
    return "/local"

def fetch():
    url = get_prefix()
    requests.get(url)
"#;

    let global_record =
        python_extract(global_code, "global_service.py").expect("global_service.py should parse");
    let local_record =
        python_extract(local_code, "local_service.py").expect("local_service.py should parse");

    let project_ir = build_project_ir(vec![global_record, local_record]);
    let evaluated = evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    );

    assert_eq!(
        evaluated.restcalls.len(),
        1,
        "exactly one restcall expected"
    );
    assert_eq!(
        evaluated.restcalls[0].target_uri, "/local",
        "local callable definition must take priority over global"
    );
}

#[test]
fn bindings_line_up_with_restcalls() {
    let code = r#"
def fetch(case_id):
    requests.get("/api/health")
    requests.get(settings.mds_url + "/cases/" + case_id)
"#;
    let record = python_extract(code, "client.py").expect("Python extraction should succeed");
    let project_ir = build_project_ir(vec![record]);
    let (evaluated, bindings) = extractor_runtime::pipeline::pass3::evaluate_with_bindings(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
        Some(&[]),
    );
    assert_eq!(bindings.len(), evaluated.restcalls.len());
    assert!(
        bindings.iter().any(|b| !b.is_empty()),
        "no residual: {:?}",
        evaluated.restcalls
    );
    for (rc, b) in evaluated.restcalls.iter().zip(&bindings) {
        let residual = rc.target_uri.contains("mds_url");
        assert_eq!(!b.is_empty(), residual, "{} -> {b:?}", rc.target_uri);
    }
}

#[test]
fn python_inline_url_arguments_keep_query_comma_and_url_keyword() {
    let code = r#"
BASE = "http://svc"

def query():
    requests.get(BASE + "/x?id=1")

def comma():
    requests.get(BASE + "/a,b")

def keyword_url():
    requests.get(timeout=5, url=BASE + "/x")
"#;

    let record = python_extract(code, "client.py").expect("Python extraction should succeed");
    let evaluated = evaluate(
        &build_project_ir(vec![record]),
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    );
    let target = |function: &str| -> String {
        let targets: Vec<&str> = evaluated
            .restcalls
            .iter()
            .filter(|r| r.function_name.starts_with(function))
            .map(|r| r.target_uri.as_str())
            .collect();
        assert_eq!(targets.len(), 1, "{function}: {targets:?}");
        targets[0].to_string()
    };

    // ends_with: whether the inline `BASE` is resolved is not what this test covers.
    assert!(target("query").ends_with("/x?id=1"));
    assert!(target("comma").ends_with("/a,b"));
    assert!(target("keyword_url").ends_with("/x"));
}
