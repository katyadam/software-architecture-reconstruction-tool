//! Configuration entries with one name are one service with all their urls.

use models::{
    CodeElementsAggregate, ConfigurationData, Endpoint, RestCall, configuration::ServiceDescription,
};
use synthesizer::direct_sdg_build;

#[test]
fn host_of_any_entry_with_the_name() {
    let entry = |name: &str, dir: &str, url: &str| ServiceDescription {
        java_analysis: None,
        name: name.into(),
        base_dir_path: dir.into(),
        urls: vec![url.into()],
    };
    let config = ConfigurationData {
        service_descriptions: vec![
            entry("beta", "src/beta", "http://beta:8080"),
            entry("beta", "src/beta-admin", "http://beta-admin"),
            entry("alpha", "src/alpha", "http://alpha"),
        ],
    };
    let elements = CodeElementsAggregate {
        endpoints: vec![Endpoint {
            uri: "/items".into(),
            file_path: "src/beta/api.py".into(),
            ..Default::default()
        }],
        restcalls: vec![RestCall {
            target_uri: "http://beta-admin/items".into(),
            file_path: "src/alpha/load.py".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let sdg = direct_sdg_build(&elements, &config, &[]);
    let targets: Vec<_> = sdg.connections.iter().map(|c| &c.target_id).collect();
    assert_eq!(targets, ["beta"]);
}
