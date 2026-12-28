//! A resolver fills in values and leaves the set of requests as it is (#325).

use std::collections::HashMap;

use env_scraper::ScopedEnv;
use extractor_runtime::pipeline::pass3::Resolver;
use models::{ConfigurationData, configuration::ServiceDescription};

use super::helpers::write;

const CLIENT: &str = "import requests\n\n\nclass C:\n    def __init__(self, base):\n        self.base = base\n\n    def get(self, path):\n        return requests.get(self.base + path)\n";
const USE: &str = "import requests\nfrom client import C\n\n\ndef load(beta_url):\n    C(\"http://gamma:8080\").get(\"/a\")\n    c = C(\"http://beta:8080\")\n    c.get(\"/items\")\n    requests.get(beta_url + \"/own\")\n";

/// The targets of all requests, in their order.
async fn targets(resolver: Option<Resolver<'_>>) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        &[("alpha/client.py", CLIENT), ("alpha/use.py", USE)],
    );
    let service = |name: &str| ServiceDescription {
        name: name.into(),
        base_dir_path: name.into(),
        urls: vec![format!("http://{name}:8080")],
        ..Default::default()
    };
    let config = ConfigurationData {
        service_descriptions: ["alpha", "beta", "gamma"].map(service).into(),
    };
    let (project, env) = (dir.path().to_path_buf(), ScopedEnv::default());
    let found =
        cli::get_all_code_elements(&project, &HashMap::new(), &env, &config, resolver, None).await;
    let calls = found.unwrap().restcalls.into_iter();
    calls.map(|call| call.target_uri).collect()
}

#[tokio::test]
async fn a_resolver_adds_no_request() {
    let plain = targets(None).await;
    let resolved = targets(Some(Resolver::Matcher)).await;

    let without_own = |targets: &[String]| -> Vec<String> {
        let others = targets.iter().filter(|uri| !uri.ends_with("/own"));
        others.cloned().collect()
    };
    assert!(plain.contains(&"http://beta:8080/items".to_string()));
    assert!(!plain.contains(&"/items".to_string()), "{plain:?}");
    assert_eq!(without_own(&resolved), without_own(&plain));
    // Its bindings are still those of this call: only the unknown address is filled in.
    assert_eq!(resolved.len(), plain.len());
    assert!(resolved.contains(&"http://beta:8080/own".to_string()));
    assert!(!plain.contains(&"http://beta:8080/own".to_string()));
}
