//! Routes composed from locators and path constants, called by another service (#71).

use std::{fs, path::Path};

use models::{ConfigurationData, configuration::ServiceDescription};
use synthesizer::direct_sdg_build;

use super::helpers::extract_from_dirs;

const PATHS: &str = "package com.x;\npublic class Paths {\n  public static final String BASE = \"/BASE\";\n  public static final String ITEM = \"/ITEM\";\n}\n";

/// Service directory, file name, code.
fn files() -> Vec<(&'static str, &'static str, String)> {
    let paths = |base: &str, item: &str| PATHS.replace("/BASE", base).replace("/ITEM", item);
    let store = [
        ("Paths", paths("/api", "/items")),
        (
            "Items",
            r#"package com.x;
@RestController @RequestMapping(Paths.BASE + "/v1")
public class Items { @GetMapping(Paths.ITEM) public String all() { return ""; } }
"#
            .to_string(),
        ),
        (
            "Orders",
            r#"package com.x;
@Path("/orders")
public class Orders { @Path("/{id}/lines") public Lines lines() { return new Lines(); } }
"#
            .to_string(),
        ),
        (
            "Lines",
            r#"package com.x;
public class Lines { @GET @Path("/first") public String first() { return ""; } }
"#
            .to_string(),
        ),
        (
            "Stock",
            r#"package com.x;
public class Stock { @GetMapping("/stock") public String stock() { return ""; } }
"#
            .to_string(),
        ),
    ];
    let shop = [
        ("Paths", paths("/shop", "/baskets")),
        (
            "StoreClient",
            r#"package com.x;
import org.springframework.web.client.RestTemplate;
public class StoreClient {
  private RestTemplate rest = new RestTemplate();
  public String items() { return rest.getForObject("http://store:8080/api/v1/items", String.class); }
  public String line() { return rest.getForObject("http://store:8080/orders/7/lines/first", String.class); }
}
"#
            .to_string(),
        ),
        (
            "StockClient",
            r#"package com.x;
@org.springframework.cloud.openfeign.FeignClient("store")
public interface StockClient { @GetMapping("/stock") String stock(); }
"#
            .to_string(),
        ),
    ];
    // Same package and classes, other values: never called.
    let decoy = [
        ("Paths", paths("/decoy", "/wrong")),
        ("Items", store[1].1.clone()),
    ];
    let in_service = |service: &'static str| move |(name, code)| (service, name, code);
    let mut all: Vec<_> = store.into_iter().map(in_service("store")).collect();
    all.extend(shop.into_iter().map(in_service("shop")));
    all.extend(decoy.into_iter().map(in_service("decoy")));
    all
}

#[test]
fn composed_routes_link_two_services() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (service, name, code) in files() {
        let package = root.join(service).join("src/main/java/com/x");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join(format!("{name}.java")), code).unwrap();
    }
    let services = ["decoy", "shop", "store"];
    let config = ConfigurationData {
        service_descriptions: services
            .map(|name| ServiceDescription {
                java_analysis: None,
                name: name.to_string(),
                base_dir_path: root.join(name).to_string_lossy().to_string(),
                urls: vec![format!("http://{name}:8080"), format!("http://{name}")],
            })
            .to_vec(),
    };
    let dirs = services.map(|s| root.join(s));
    let aggregate = extract_from_dirs(&dirs.each_ref().map(|d| d as &Path));

    let mut served: Vec<_> = aggregate
        .endpoints
        .iter()
        .map(|e| {
            let path = Path::new(&e.file_path).strip_prefix(root).unwrap();
            let service = path.iter().next().unwrap().to_string_lossy();
            format!("{service} {}", e.uri)
        })
        .collect();
    served.sort();
    assert_eq!(
        served,
        [
            "decoy /decoy/v1/wrong",
            "store /api/v1/items",
            "store /orders/{id}/lines/first",
            "store /stock",
        ]
    );

    let sdg = direct_sdg_build(&aggregate, &config, &[]);
    let mut links: Vec<_> = sdg
        .connections
        .iter()
        .flat_map(|c| {
            c.requests
                .iter()
                .map(move |r| format!("{} -> {} {}", c.source_id, c.target_id, r.endpoint.uri))
        })
        .collect();
    links.sort();
    assert_eq!(
        links,
        [
            "shop -> store /api/v1/items",
            "shop -> store /orders/{id}/lines/first",
            "shop -> store /stock",
        ]
    );
}
