//! A host that the deployment runs from an image of others is no service of the project.

use models::{
    CodeElementsAggregate, ConfigurationData, Endpoint, RestCall, configuration::ServiceDescription,
};
use synthesizer::direct_sdg_build;

#[test]
fn a_pulled_host_has_no_candidate() {
    let service = |name: &str| ServiceDescription {
        java_analysis: None,
        name: name.into(),
        base_dir_path: format!("src/{name}"),
        urls: vec![format!("http://{name}")],
    };
    let config = ConfigurationData {
        service_descriptions: vec![service("alpha"), service("beta")],
    };
    let linked = |target: &str| {
        let elements = CodeElementsAggregate {
            endpoints: vec![Endpoint {
                uri: "/items".into(),
                file_path: "src/beta/app.py".into(),
                ..Default::default()
            }],
            restcalls: vec![RestCall {
                target_uri: target.into(),
                file_path: "src/alpha/app.py".into(),
                ..Default::default()
            }],
            pulled_hosts: vec!["store".into()],
            ..Default::default()
        };
        direct_sdg_build(&elements, &config, &[]).connections.len()
    };
    assert_eq!(linked("http://Store:80/items"), 0);
    for target in ["http://other/items", "http://{store}/items", "/items"] {
        assert_eq!(linked(target), 1, "{target}");
    }
}
