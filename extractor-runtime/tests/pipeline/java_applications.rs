//! JAX-RS application paths (#191) and subresources of another build module (#193).

use std::collections::HashMap;

use extractor_runtime::pipeline::context_paths::apply_application_paths;
use extractor_runtime::pipeline::pass3::{pass_attr, pass_module};
use extractor_runtime::pipeline::{build_project_ir_of, evaluate};
use java_extractor::extraction::extract_syntactic;
use models::configuration::ServiceDescription;

/// Sorted endpoint URIs of `(path, code)` files, services `beta` and `other`.
fn uris(files: &[(&str, &str)]) -> Vec<String> {
    let services = ["beta", "other"].map(|name| ServiceDescription {
        name: name.into(),
        base_dir_path: name.into(),
        ..Default::default()
    });
    let records = files
        .iter()
        .map(|(path, code)| match code.starts_with("package") {
            true => extract_syntactic(code, path),
            false => extract_syntactic(&format!("package com.x;\n{code}"), path),
        })
        .collect::<Result<_, _>>()
        .expect("Java parses");
    let mut project = build_project_ir_of(records, &services);
    apply_application_paths(&mut project, &services);
    let none = HashMap::new();
    let attrs = pass_attr::resolve_all(&project, &none);
    let consts = pass_module::resolve_all(&project, &none, &attrs);
    let endpoints = evaluate(&project, &none, &attrs, &consts).endpoints;
    let mut uris: Vec<String> = endpoints.into_iter().map(|e| e.uri).collect();
    uris.sort();
    uris
}

const ITEMS: &str =
    r#"@Path("/items") public class Items { @GET public String all() { return ""; } }"#;
const ORDERS: &str =
    r#"@Path("/orders") public class Orders { @GET public String all() { return ""; } }"#;

fn app(name: &str, path: &str, body: &str) -> String {
    format!("@ApplicationPath({path}) public class {name} extends Application {{ {body} }}")
}

#[test]
fn application_path_is_on_every_resource_of_its_service() {
    let spring =
        r#"@RestController public class C { @GetMapping("/plain") String c() { return ""; } }"#;
    for (path, prefix) in [
        ("\"/rest\"", "/rest"),
        ("\"rest/\"", "/rest"),
        ("value = \"/rest/*\"", "/rest"),
        ("Paths.REST + \"/v1\"", "/rest/v1"),
        ("ROOT", "/own"),
        ("\"/\"", ""),
        ("\"\"", ""),
        ("Lib.UNKNOWN", ""),
    ] {
        let app = app("App", path, "static final String ROOT = \"/own\";");
        let mut want = vec![
            format!("{prefix}/items"),
            "/orders".to_string(),
            "/plain".to_string(),
        ];
        want.sort();
        let got = uris(&[
            ("beta/web/src/main/java/com/x/App.java", &app),
            (
                "beta/web/src/main/java/com/x/Paths.java",
                r#"class Paths { static final String REST = "/rest"; }"#,
            ),
            ("beta/web/src/main/java/com/x/C.java", spring),
            ("beta/impl/src/main/java/com/x/Items.java", ITEMS),
            ("other/src/main/java/com/x/Orders.java", ORDERS),
        ]);
        assert_eq!(got, want, "{path}");
    }
}

#[test]
fn several_applications_serve_what_they_name() {
    let of = |a: &str, b: &str| {
        let (a, b) = (app("A", "\"/a\"", a), app("B", "\"/b\"", b));
        uris(&[
            ("beta/src/main/java/com/x/A.java", &a),
            ("beta/src/main/java/com/x/B.java", &b),
            ("beta/src/main/java/com/x/Items.java", ITEMS),
            ("beta/src/main/java/com/x/Orders.java", ORDERS),
        ])
    };
    let items = "Set<Class<?>> getClasses() { return Set.of(Items.class); }";
    let orders = "B() { register(new Orders()); }";
    assert_eq!(of("", ""), ["/items", "/orders"]);
    assert_eq!(of(items, orders), ["/a/items", "/b/orders"]);
    assert_eq!(of(items, items), ["/a/items", "/b/items", "/orders"]);
    assert_eq!(of(items, ""), ["/a/items", "/b/items", "/b/orders"]);
}

#[test]
fn implementations_other_modules_and_namesakes() {
    let class =
        |name: &str| format!("Set<Class<?>> getClasses() {{ return Set.of({name}.class); }}");
    let (a, b) = (
        app("A", "\"/a\"", &class("ItemsImpl")),
        app("B", "\"/b\"", &class("Orders")),
    );
    let api = r#"@Path("/items") public interface Items { @GET String all(); }"#;
    // `@Path` is on the interface of the named class; the other module names `Orders`.
    let got = uris(&[
        ("beta/api/src/main/java/com/x/A.java", &a),
        ("beta/web/src/main/java/com/x/B.java", &b),
        ("beta/api/src/main/java/com/x/Items.java", api),
        (
            "beta/api/src/main/java/com/x/ItemsImpl.java",
            "class ItemsImpl implements Items {}",
        ),
        ("beta/api/src/main/java/com/x/Orders.java", ORDERS),
    ]);
    assert_eq!(got, ["/a/items", "/b/orders"]);
    // A named class counts itself, else with every interface; a qualified name is no other class.
    let (a, b) = (
        app("A", "\"/v1\"", &class("com.x.old.Items")),
        app("B", "\"/v2\"", &class("Both")),
    );
    let got = uris(&[
        ("beta/src/main/java/com/x/A.java", &a),
        ("beta/src/main/java/com/x/B.java", &b),
        ("beta/src/main/java/com/x/Items.java", api),
        (
            "beta/src/main/java/com/x/Orders.java",
            &ORDERS.replace("class", "interface"),
        ),
        (
            "beta/src/main/java/com/x/Both.java",
            "class Both implements Items, Orders {}",
        ),
        (
            "beta/src/main/java/com/x/old/Items.java",
            &format!("package com.x.old;\n{ITEMS}"),
        ),
    ]);
    assert_eq!(got, ["/v1/items", "/v2/items", "/v2/orders"]);
    let (a, b) = (
        app("A", "\"/v1\"", &class("V1.Items")),
        app("B", "\"/v2\"", &class("V2.Items")),
    );
    let nested = |x: &str| {
        format!(
            r#"@Path("/items") static class Items {{ @GET @Path("{x}") String x() {{ return ""; }} }}"#
        )
    };
    let v1 = format!(
        "class V1 {{ {} }}\nclass V2 {{ {} }}",
        nested("/one"),
        nested("/two")
    );
    let got = uris(&[
        ("beta/src/main/java/com/x/A.java", &a),
        ("beta/src/main/java/com/x/B.java", &b),
        ("beta/src/main/java/com/x/V1.java", &v1),
    ]);
    assert_eq!(got, ["/v1/items/one", "/v2/items/two"]);
}

const ROOT: &str =
    r#"@Path("/r") public class Root { @Path("/sub") public Sub sub() { return null; } }"#;
const SUB: &str = r#"public class Sub { @GET @Path("/x") public String x() { return ""; } }"#;

#[test]
fn locator_finds_the_only_type_in_the_modules_of_its_service() {
    let root = "beta/api/src/main/java/com/x/Root.java";
    let sub = "beta/impl/src/main/java/com/x/Sub.java";
    let app = app("App", "\"/rest\"", "");
    let app = ("beta/web/src/main/java/com/x/App.java", app.as_str());
    assert_eq!(uris(&[(root, ROOT), (sub, SUB)]), ["/r/sub/x"]);
    assert_eq!(uris(&[(root, ROOT), (sub, SUB), app]), ["/rest/r/sub/x"]);
    for (other, want) in [
        ("beta/web/src/main/java/com/x/Sub.java", ["/x", "/x"]),
        ("beta/web/src/test/java/com/x/Sub.java", ["/r/sub/x", "/x"]),
        ("beta/api/src/main/java/com/x/Sub.java", ["/r/sub/x", "/x"]),
        ("other/src/main/java/com/x/Sub.java", ["/r/sub/x", "/x"]),
    ] {
        assert_eq!(
            uris(&[(root, ROOT), (sub, SUB), (other, SUB)]),
            want,
            "{other}"
        );
    }
    let elsewhere = "other/src/main/java/com/x/Sub.java";
    assert_eq!(uris(&[(root, ROOT), (elsewhere, SUB)]), ["/x"]);
    // A package called `test` is main code.
    let (root, sub) = (
        "beta/api/src/main/java/com/x/test/Root.java",
        "beta/impl/src/main/java/com/x/test/Sub.java",
    );
    let [of_root, of_sub] = [ROOT, SUB].map(|code| format!("package com.x.test;\n{code}"));
    assert_eq!(uris(&[(root, &of_root), (sub, &of_sub)]), ["/r/sub/x"]);
}

#[test]
fn own_module_goes_first() {
    let root = format!("import com.y.*;\n{ROOT}");
    let files = [
        (
            "beta/web/src/main/java/com/x/Root.java",
            format!("package com.x;\n{root}"),
        ),
        (
            "beta/web/src/main/java/com/y/Sub.java",
            format!("package com.y;\n{SUB}"),
        ),
        (
            "beta/batch/src/main/java/com/x/Sub.java",
            format!("package com.x;\n{SUB}"),
        ),
    ];
    let files: Vec<_> = files.iter().map(|(p, c)| (*p, c.as_str())).collect();
    assert_eq!(uris(&files), ["/r/sub/x", "/x"]);
}
