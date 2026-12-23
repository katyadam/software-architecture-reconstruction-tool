use models::{ConfigurationData, configuration::ServiceDescription};
use std::path::Path;
use synthesizer::{
    connectors::dto::Constant, direct_cm_build, direct_imcg_build, direct_sdg_build,
};

use super::helpers::{extract_from_dirs, fixture_base, write};

#[tokio::test]
async fn java_two_services_full_pipeline() {
    let base = fixture_base();
    let order_dir = format!("{}/java_order_service", base);
    let billing_dir = format!("{}/java_billing_service", base);

    let aggregate = extract_from_dirs(&[Path::new(&order_dir), Path::new(&billing_dir)]);

    // Extraction assertions
    assert!(
        aggregate.endpoints.len() >= 4,
        "OrderController should produce 4 endpoints, got {}",
        aggregate.endpoints.len()
    );
    assert!(
        aggregate.restcalls.len() >= 2,
        "OrderClient should produce 2 REST calls, got {}",
        aggregate.restcalls.len()
    );
    assert!(
        aggregate.entities.len() >= 3,
        "Should have Order, OrderItem, Invoice, got {}",
        aggregate.entities.len()
    );

    // Symbolic evaluation should have resolved "http://ts-order-service"
    let has_resolved_url = aggregate
        .restcalls
        .iter()
        .any(|r| r.target_uri.contains("http://ts-order-service"));
    assert!(
        has_resolved_url,
        "Symbolic evaluation should resolve ts-order-service URL in REST calls"
    );

    let config = ConfigurationData {
        service_descriptions: vec![
            ServiceDescription {
                java_analysis: None,
                name: "order-service".to_string(),
                base_dir_path: order_dir.clone(),
                urls: vec![
                    "http://ts-order-service".to_string(),
                    "http://localhost:8080".to_string(),
                ],
            },
            ServiceDescription {
                java_analysis: None,
                name: "billing-service".to_string(),
                base_dir_path: billing_dir.clone(),
                urls: vec!["http://billing-service:8081".to_string()],
            },
        ],
    };
    let constants: Vec<Constant> = vec![];

    let cm = direct_cm_build(&aggregate, &config);
    let sdg = direct_sdg_build(&aggregate, &config, &constants);
    let imcg = direct_imcg_build(&aggregate, &config, &sdg);

    // SDG assertions
    assert_eq!(
        sdg.services.len(),
        2,
        "SDG should have 2 services: order-service and billing-service"
    );
    let order_svc = sdg
        .services
        .iter()
        .find(|s| s.name == "order-service")
        .expect("order-service must be present in SDG");
    assert_eq!(
        order_svc.endpoints.len(),
        4,
        "order-service should expose 4 endpoints"
    );
    assert!(
        sdg.connections.len() >= 1,
        "billing-service should connect to order-service via REST"
    );
    let billing_to_order = sdg
        .connections
        .iter()
        .find(|c| c.source_id == "billing-service" && c.target_id == "order-service");
    assert!(
        billing_to_order.is_some(),
        "Expected a connection from billing-service -> order-service, connections: {:?}",
        sdg.connections
            .iter()
            .map(|c| format!("{}->{}", c.source_id, c.target_id))
            .collect::<Vec<_>>()
    );
    assert!(
        billing_to_order.unwrap().requests.len() >= 1,
        "Connection should have at least 1 matched endpoint-restcall pair"
    );

    // CM assertions
    assert!(
        cm.entities.len() >= 3,
        "CM should contain at least 3 assigned entities"
    );
    let order_service_entities: Vec<_> = cm
        .entities
        .iter()
        .filter(|e| e.service_name == "order-service")
        .collect();
    let billing_service_entities: Vec<_> = cm
        .entities
        .iter()
        .filter(|e| e.service_name == "billing-service")
        .collect();
    assert!(
        order_service_entities.len() >= 2,
        "Order and OrderItem should be in order-service"
    );
    assert!(
        billing_service_entities.len() >= 1,
        "Invoice should be in billing-service"
    );

    // IMCG assertions
    assert!(
        !imcg.callables.is_empty(),
        "IMCG should contain callables from both services"
    );
    assert!(
        !imcg.calls.is_empty(),
        "IMCG should contain calls (intra- and/or inter-service)"
    );
}

/// Edges between services and calls in the IMCG of an `alpha` whose class `Caller` has `member`.
fn edges_and_calls(member: &str) -> (Vec<(String, String)>, usize) {
    let dir = tempfile::tempdir().expect("temporary project directory");
    let caller = format!(
        "package a;\npublic class Caller {{\n  static RestTemplate rest = new RestTemplate();\n  {member}\n}}\n"
    );
    let controller = "package b;\n@RestController\npublic class Items {\n  @GetMapping(\"/items\")\n  public String all() { return \"\"; }\n}\n";
    write(
        dir.path(),
        &[
            ("alpha/Caller.java", caller.as_str()),
            (
                "alpha/Urls.java",
                "package a;\nclass Urls { static final String BASE = \"http://beta:8080\"; }\n",
            ),
            ("beta/Items.java", controller),
        ],
    );
    let service = |name: &str| ServiceDescription {
        java_analysis: None,
        name: name.to_string(),
        base_dir_path: dir.path().join(name).to_string_lossy().into_owned(),
        urls: vec![format!("http://{name}:8080")],
    };
    let config = ConfigurationData {
        service_descriptions: vec![service("alpha"), service("beta")],
    };
    let aggregate = extract_from_dirs(&[dir.path()]);
    let sdg = direct_sdg_build(&aggregate, &config, &[]);
    let imcg = direct_imcg_build(&aggregate, &config, &sdg);
    let edges = sdg
        .connections
        .iter()
        .map(|c| (c.source_id.clone(), c.target_id.clone()))
        .collect();
    let calls = serde_json::to_value(&imcg.calls).expect("calls serialize");
    let calls = calls.as_array().map_or(0, |calls| {
        calls.iter().filter(|c| !c["request"].is_null()).count()
    });
    (edges, calls)
}

#[test]
fn rest_call_in_a_constructor_is_linked() {
    let edge = vec![("alpha".to_string(), "beta".to_string())];
    for url in [
        "\"http://beta:8080/items\"",
        "Urls.BASE + \"/items\"",
        "url",
    ] {
        let member = format!(
            "Caller() {{ String url = Urls.BASE + \"/items\"; rest.getForObject({url}, String.class); }}"
        );
        assert_eq!(edges_and_calls(&member), (edge.clone(), 1), "{url}");
    }
}

/// No callable encloses these calls: the SDG has the edge, the IMCG goes without.
#[test]
fn rest_call_outside_every_callable_does_not_abort() {
    let call = "rest.getForObject(\"http://beta:8080/items\", String.class)";
    let edge = vec![("alpha".to_string(), "beta".to_string())];
    for member in [
        format!("String s = {call};"),
        format!("static {{ {call}; }}"),
        format!("{{ {call}; }}"),
        format!("Runnable r = () -> {call};"),
    ] {
        assert_eq!(edges_and_calls(&member), (edge.clone(), 0), "{member}");
    }
}
