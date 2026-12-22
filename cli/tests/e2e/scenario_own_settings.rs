//! Same-named settings in several services: each service keeps its own (#101).

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use env_scraper::ScopedEnv;
use models::ConfigurationData;

const RUNS: usize = 30;

const SETTINGS: &str = "class Settings:\n    cds_url: str = \"\"\n\nsettings = Settings()\n";
const CLIENT: &str = "import requests\nfrom app.settings import settings\n\n\ndef fetch():\n    requests.get(f\"{settings.cds_url}/items\")\n";

fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// `service directory -> call target`, one call per service.
async fn targets(root: &Path) -> Vec<(String, String)> {
    let config = ConfigurationData {
        service_descriptions: vec![],
    };
    let mut external = HashMap::new();
    let scraped = ScopedEnv::scrape(root).layer_under(&mut external);
    let got = cli::get_all_code_elements(
        &root.to_path_buf(),
        &external,
        &scraped,
        &config,
        None,
        None,
    )
    .await
    .unwrap();
    let mut out: Vec<_> = got
        .restcalls
        .iter()
        .map(|rc| {
            let rel = Path::new(&rc.file_path).strip_prefix(root).unwrap();
            let service = rel.iter().next().unwrap().to_string_lossy().to_string();
            (service, rc.target_uri.clone())
        })
        .collect();
    out.sort();
    out
}

async fn assert_own(files: &[(&str, &str)]) {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), files);
    let want = [
        ("alpha", "http://cds-a:1/items"),
        ("beta", "http://cds-b:2/items"),
    ]
    .map(|(s, u)| (s.to_string(), u.to_string()));
    for _ in 0..RUNS {
        assert_eq!(targets(dir.path()).await, want);
    }
}

#[tokio::test]
async fn own_env_file_wins() {
    assert_own(&[
        ("alpha/app/settings.py", SETTINGS),
        ("alpha/app/client.py", CLIENT),
        ("alpha/sample.env", "CDS_URL=http://cds-a:1"),
        ("beta/app/settings.py", SETTINGS),
        ("beta/app/client.py", CLIENT),
        ("beta/sample.env", "CDS_URL=http://cds-b:2"),
    ])
    .await;
}

#[tokio::test]
async fn own_prefixed_name_beats_foreign_exact_name() {
    assert_own(&[
        ("alpha/app/settings.py", SETTINGS),
        ("alpha/app/client.py", CLIENT),
        ("alpha/.env", "CDS_URL=http://cds-a:1"),
        ("beta/app/settings.py", SETTINGS),
        ("beta/app/client.py", CLIENT),
        ("beta/sample.env", "ZETA_CDS_URL=http://cds-b:2"),
    ])
    .await;
}

#[tokio::test]
async fn own_compose_block_wins() {
    assert_own(&[
        ("alpha/app/settings.py", SETTINGS),
        ("alpha/app/client.py", CLIENT),
        ("beta/app/settings.py", SETTINGS),
        ("beta/app/client.py", CLIENT),
        (
            "docker-compose.yml",
            "services:\n  alpha:\n    image: alpha\n    environment:\n      CDS_URL: http://cds-a:1\n  second:\n    build: ./beta\n    environment:\n      - CDS_URL=http://cds-b:2\n",
        ),
    ])
    .await;
}

#[tokio::test]
async fn bare_env_name_resolves_to_own_value() {
    let client = "import requests\n\n\ndef fetch():\n    requests.get(f\"{CDS_URL}/items\")\n";
    assert_own(&[
        ("alpha/client.py", client),
        ("alpha/.env", "CDS_URL=http://cds-a:1"),
        ("beta/client.py", client),
        ("beta/.env", "CDS_URL=http://cds-b:2"),
    ])
    .await;
}

#[tokio::test]
async fn own_class_constant_wins() {
    let client = |host: &str| {
        format!(
            "package com.x;\nimport org.springframework.web.client.RestTemplate;\npublic class Client {{\n  private static final String BASE = \"http://{host}\";\n  private RestTemplate restTemplate = new RestTemplate();\n  public String get() {{ return restTemplate.getForObject(BASE + \"/items\", String.class); }}\n}}\n"
        )
    };
    assert_own(&[
        ("alpha/src/com/x/Client.java", &client("cds-a:1")),
        ("beta/src/com/x/Client.java", &client("cds-b:2")),
    ])
    .await;
}
