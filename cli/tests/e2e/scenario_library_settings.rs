//! Settings that a library reads from the environment have the value that the deployment sets
//! (#199).

use std::collections::{BTreeSet, HashMap};

use env_scraper::ScopedEnv;
use models::{ConfigurationData, configuration::ServiceDescription};

use super::helpers::write;

const SETTINGS: &str = "from pydantic_settings import BaseSettings\n\nclass Settings(BaseSettings):\n    base: str = 'http://default'\n\nsettings = Settings()\n";
const CLIENT: &str = "import requests\nfrom conf import settings\n\ndef go():\n    requests.get(settings.base + '/items')\n";

/// `environment` of `alpha` in a compose file.
fn compose(environment: &str) -> String {
    format!("services:\n  alpha:\n    build: ./alpha\n    environment: {{{environment}}}\n")
}

/// The targets of the requests, with and without the deployment.
async fn targets(files: &[(&str, &str)]) -> [Vec<String>; 2] {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    write(&root, files);
    let service = |name: &str| ServiceDescription {
        java_analysis: None,
        name: name.to_string(),
        base_dir_path: root.join(name).to_string_lossy().to_string(),
        urls: vec![format!("http://{name}:80")],
    };
    let config = ConfigurationData {
        service_descriptions: ["alpha", "beta"].map(service).to_vec(),
    };
    let mut external = HashMap::new();
    let scraped = ScopedEnv::scrape(&root)
        .with_deployment(&root, &config.service_descriptions)
        .layer_under(&mut external);
    let mut found = Vec::new();
    for (external, scraped) in [(external, scraped), (HashMap::new(), ScopedEnv::default())] {
        let got = cli::get_all_code_elements(&root, &external, &scraped, &config, None, None)
            .await
            .unwrap();
        let targets: BTreeSet<_> = got.restcalls.into_iter().map(|r| r.target_uri).collect();
        found.push(targets.into_iter().collect());
    }
    found.try_into().unwrap()
}

/// With `conf` and `client` in `alpha`.
async fn of(conf: &str, client: &str, environment: &str) -> [Vec<String>; 2] {
    let compose = compose(environment);
    targets(&[
        ("alpha/conf.py", conf),
        ("alpha/client.py", client),
        ("docker-compose.yml", &compose),
    ])
    .await
}

fn both(deployed: &str, default: &str) -> [Vec<String>; 2] {
    [deployed, default].map(|base| vec![format!("{base}/items")])
}

#[tokio::test]
async fn deployed_value_wins_over_the_default() {
    let want = both("http://beta", "http://default");
    assert_eq!(of(SETTINGS, CLIENT, "BASE: http://beta").await, want);
    let in_module = format!("{SETTINGS}URL = settings.base + '/items'\n");
    let client = "import requests\nfrom conf import URL\n\ndef go():\n    requests.get(URL)\n";
    assert_eq!(of(&in_module, client, "BASE: http://beta").await, want);
    let object = "import requests\nfrom conf import Settings\n\nclass Client:\n    def __init__(self):\n        self.url = Settings().base\n        self.conf = Settings()\n\n    def go(self):\n        requests.get(self.conf.base + '/items')\n";
    assert_eq!(of(SETTINGS, object, "BASE: http://beta").await, want);
}

#[tokio::test]
async fn default_counts_only_for_a_variable_that_is_not_set() {
    let want = both("http://default", "http://default");
    assert_eq!(of(SETTINGS, CLIENT, "OTHER: http://beta").await, want);
    let secret = "kind: Deployment\nmetadata: {name: alpha}\nspec:\n  template:\n    spec:\n      containers:\n        - name: alpha\n          image: x\n          env:\n            - name: BASE\n              valueFrom: {secretKeyRef: {name: s, key: k}}\n";
    let [deployed, _] = targets(&[
        ("alpha/conf.py", SETTINGS),
        ("alpha/client.py", CLIENT),
        ("k/alpha.yaml", secret),
    ])
    .await;
    assert_eq!(deployed, ["{settings.base}/items"]);
}

#[tokio::test]
async fn argument_wins_over_the_deployed_value() {
    let conf = SETTINGS.replace("Settings()", "Settings(base='http://passed')");
    let want = both("http://passed", "http://passed");
    assert_eq!(of(&conf, CLIENT, "BASE: http://beta").await, want);
    let renamed = "import requests\nfrom conf import Settings as S\nsettings = S(base='http://passed')\n\ndef go():\n    requests.get(settings.base + '/items')\n";
    assert_eq!(of(SETTINGS, renamed, "BASE: http://beta").await[0], want[0]);
    let local = "import requests\nfrom conf import Settings\nsettings = Settings()\n\ndef go():\n    settings = Settings(base='http://passed')\n    requests.get(settings.base + '/items')\n";
    assert_eq!(of(SETTINGS, local, "BASE: http://beta").await[0], want[0]);
}

#[tokio::test]
async fn loopback_address_is_not_deployed() {
    let want = both("http://default", "http://default");
    let deployed = "BASE: http://localhost:81";
    assert_eq!(of(SETTINGS, CLIENT, deployed).await, want);
}

#[tokio::test]
async fn constructor_can_change_the_deployed_value() {
    let conf = SETTINGS.replace(
        "\n\nsettings",
        "\n\n    def __init__(self):\n        super().__init__()\n        self.base = self.base + '/api'\n\nsettings",
    );
    let want = both("http://beta/api", "http://default/api");
    assert_eq!(of(&conf, CLIENT, "BASE: http://beta").await, want);
}

#[tokio::test]
async fn shared_settings_have_the_value_of_each_service() {
    let compose = "services:\n  alpha:\n    build: ./alpha\n    environment: {BASE: 'http://a'}\n  beta:\n    build: ./beta\n    environment: {BASE: 'http://b'}\n";
    let client = CLIENT.replace("conf", "common.conf");
    let [deployed, default] = targets(&[
        ("common/__init__.py", ""),
        ("common/conf.py", SETTINGS),
        ("alpha/client.py", &client),
        ("beta/client.py", &client),
        ("docker-compose.yml", compose),
    ])
    .await;
    assert_eq!(deployed, ["http://a/items", "http://b/items"]);
    assert_eq!(default, ["http://default/items"]);
}

#[tokio::test]
async fn environs_reads_the_environment() {
    let conf = "from environs import Env\nenv = Env()\nwith env.prefixed('A_'):\n    BASE = env.str('BASE', 'http://default')\n";
    let client =
        "import requests\nfrom conf import BASE\n\ndef go():\n    requests.get(BASE + '/items')\n";
    let environment = "BASE: http://other, A_BASE: http://beta";
    let [deployed, _] = of(conf, client, environment).await;
    assert_eq!(deployed, ["http://beta/items"]);
}

#[tokio::test]
async fn object_made_by_a_class_method() {
    let conf = "import os\nfrom dataclasses import dataclass\n\n@dataclass\nclass Conf:\n    base: str\n\n    @classmethod\n    def load(cls):\n        values = {'base': os.getenv('BASE', 'http://default')}\n        return cls(**values)\n\nsettings = Conf.load()\n";
    let want = both("http://beta", "http://default");
    assert_eq!(of(conf, CLIENT, "BASE: http://beta").await, want);
}

#[tokio::test]
async fn example_file_replaces_no_default_that_tells_the_service() {
    let local = SETTINGS.replace("http://default", "http://localhost:80");
    let open = SETTINGS.replace("base: str = 'http://default'", "base: str");
    for (conf, want) in [
        (SETTINGS, "http://default/items"),
        (&local, "http://example/items"),
        (&open, "http://example/items"),
    ] {
        let [deployed, _] = targets(&[
            ("alpha/conf.py", conf),
            ("alpha/m.py", CLIENT),
            ("alpha/.env.example", "BASE=http://example\n"),
        ])
        .await;
        assert_eq!(deployed, [want]);
    }
}
