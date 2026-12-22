//! Java routes that need another type or class: subresource locators, path constants (#71).

use std::collections::HashMap;

use java_extractor::extraction::extract_syntactic;

use super::framework_endpoints::{java_uris, uris_with};

const DIR: &str = "svc/src/main/java/com/x";

/// `(path, code)` files of package `com.x`, each given as `(class, declarations)`.
fn uris(files: &[(&str, &str)]) -> Vec<String> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(class, code)| {
            (
                format!("{DIR}/{class}.java"),
                format!("package com.x;\n{code}"),
            )
        })
        .collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    java_uris(&files)
}

const ROOT: &str = r#"@Path("/r") public class Root {
    @GET public String list() { return ""; }
    @Path("/sub") public Sub sub() { return new Sub(); }
}"#;
const SUB: &str = r#"public class Sub { @GET @Path("/{id}") public String get() { return ""; } }"#;

#[test]
fn locator_prefixes_the_methods_of_its_type() {
    assert_eq!(uris(&[("Root", ROOT), ("Sub", SUB)]), ["/r", "/r/sub/{id}"]);
}

#[test]
fn locator_type_is_found_through_imports() {
    let sub = |package: &str| format!("package {package};\n{SUB}");
    let (api, other) = (sub("com.x.api"), sub("com.x.other"));
    for import in ["com.x.api.Sub", "com.x.api.*"] {
        let root = format!("package com.x;\nimport {import};\n{ROOT}");
        assert_eq!(
            java_uris(&[
                (&format!("{DIR}/Root.java"), &root),
                (&format!("{DIR}/api/Sub.java"), &api),
                (&format!("{DIR}/other/Sub.java"), &other),
            ]),
            ["/r", "/r/sub/{id}", "/{id}"],
            "{import}"
        );
    }
}

#[test]
fn locator_does_not_reach_another_service() {
    let root = format!("package com.x;\n{ROOT}");
    let sub = format!("package com.x;\n{SUB}");
    assert_eq!(
        java_uris(&[
            ("a/src/main/java/com/x/Root.java", &root),
            ("b/src/main/java/com/x/Sub.java", &sub),
        ]),
        ["/r", "/{id}"]
    );
}

#[test]
fn locator_of_nested_type_and_class_token() {
    let root = r#"@Path("/r") public class Root {
    @Path("/n") public Nested n() { return null; }
    @Path("/c") public Class<Sub> c() { return Sub.class; }
    @Path("/o") public Outer.Inner o() { return null; }
    public static class Nested { @GET @Path("x") public String x() { return ""; } }
}"#;
    let outer = r#"public class Outer {
    public static class Inner { @GET public String i() { return ""; } }
}"#;
    assert_eq!(
        uris(&[("Root", root), ("Sub", SUB), ("Outer", outer)]),
        ["/r/c/{id}", "/r/n/x", "/r/o"]
    );
}

#[test]
fn located_root_resource_is_served_twice() {
    let sub = format!("@Path(\"/own\") {SUB}");
    assert_eq!(
        uris(&[("Root", ROOT), ("Sub", &sub)]),
        ["/own/{id}", "/r", "/r/sub/{id}"]
    );
}

#[test]
fn locator_chain_and_cycle_stay_bounded() {
    let sub = r#"public class Sub {
    @GET public String get() { return ""; }
    @Path("/child") public Sub child() { return this; }
    @Path("/leaf") public Leaf leaf() { return null; }
}"#;
    let leaf = r#"public class Leaf {
    @GET public String get() { return ""; }
    @Path("/up") public Sub up() { return null; }
}"#;
    assert_eq!(
        uris(&[("Root", ROOT), ("Sub", sub), ("Leaf", leaf)]),
        ["/r", "/r/sub", "/r/sub/leaf"]
    );
}

#[test]
fn unlisted_verb_is_not_a_locator() {
    let root = r#"@Path("/r") public class Root {
    @HEAD @Path("/h") public Response h() { return null; }
    @Path("/any") public Object any() { return null; }
}"#;
    assert_eq!(uris(&[("Root", root)]), ["/r/h"]);
}

const PATHS: &str = r#"public class Paths {
    public static final String BASE = "/api";
    public static final String ITEM = "/items";
    public static final String FULL = BASE + ITEM;
    public static class V1 { public static final String A = BASE + "/v1"; }
}"#;
/// Declares the names of `PATHS` with other values.
const DECOY: &str = r#"public class Decoy {
    public static final String BASE = "/wrong";
    public static final String ITEM = "/wrong";
    public static final String FULL = "/wrong";
}"#;

fn controller(class_path: &str, method_path: &str) -> String {
    format!(
        "@RequestMapping({class_path}) public class C {{\n@GetMapping({method_path}) public String x() {{ return \"\"; }}\n}}"
    )
}

#[test]
fn path_constants_read_their_own_class() {
    for (class_path, method_path, expected) in [
        ("\"\"", "Paths.ITEM", "/items"),
        ("Paths.BASE", "Paths.ITEM", "/api/items"),
        ("Paths.BASE + \"/users\"", "\"/x\"", "/api/users/x"),
        ("\"/a\" + Paths.ITEM + \"/b\"", "\"/x\"", "/a/items/b/x"),
        ("\"\"", "Paths.ITEM + \"/{id}\"", "/items/{id}"),
        (
            "\"\"",
            "value = Paths.ITEM /* all */ + \"/a+b\"",
            "/items/a+b",
        ),
        ("\"/a\" + \"b\"", "Paths.FULL", "/ab/api/items"),
        ("Paths.V1.A", "\"/x\"", "/api/v1/x"),
        ("com.x.Paths.BASE", "com.x.Paths.ITEM", "/api/items"),
    ] {
        let c = controller(class_path, method_path);
        assert_eq!(
            uris(&[("A", DECOY), ("C", &c), ("Decoy", DECOY), ("Paths", PATHS)]),
            [expected],
            "{class_path} {method_path}"
        );
    }
}

#[test]
fn path_array_mixes_constants_and_literals() {
    let c = controller("{Paths.BASE, \"/b\"}", "{Paths.ITEM + \"/x\", \"/x\"}");
    assert_eq!(
        uris(&[("Decoy", DECOY), ("C", &c), ("Paths", PATHS)]),
        ["/api/items/x", "/api/x", "/b/items/x", "/b/x"]
    );
}

#[test]
fn bare_constant_is_own_or_statically_imported() {
    let own = r#"public class C {
    private static final String ITEM = "/own";
    @GetMapping(ITEM) public String x() { return ""; }
}
class B {
    private static final String ITEM = "/second";
    @GetMapping(ITEM) public String y() { return ""; }
}"#;
    assert_eq!(uris(&[("A", DECOY), ("C", own)]), ["/own", "/second"]);
    for import in ["com.x.Paths.ITEM", "com.x.Paths.*"] {
        let c = format!("import static {import};\n{}", controller("\"/c\"", "ITEM"));
        assert_eq!(
            uris(&[("A", DECOY), ("C", &c), ("Paths", PATHS)]),
            ["/c/items"],
            "{import}"
        );
    }
}

#[test]
fn constant_of_a_class_outside_the_project_stays_unresolved() {
    for (import, name) in [
        ("import org.lib.Paths;", "Paths.ITEM"),
        ("import static org.lib.Paths.ITEM;", "ITEM"),
        ("", "Paths.ITEM"),
    ] {
        let c = format!("{import}\n{}", controller(name, name));
        assert_eq!(uris(&[("Decoy", DECOY), ("C", &c)]), [name], "{name}");
    }
}

#[test]
fn same_class_in_two_services_reads_the_own_one() {
    let file = |code: &str| format!("package com.x;\n{code}");
    let c = file(&controller("Paths.BASE", "Paths.ITEM"));
    let paths = |v: &str| {
        file(&format!(
            "public class Paths {{ static final String BASE = \"/{v}\"; static final String ITEM = \"/i{v}\"; }}"
        ))
    };
    let (a, b) = (paths("a"), paths("b"));
    assert_eq!(
        java_uris(&[
            ("a/src/main/java/com/x/C.java", &c),
            ("a/src/main/java/com/x/Paths.java", &a),
            ("b/src/main/java/com/x/C.java", &c),
            ("b/src/main/java/com/x/Paths.java", &b),
        ]),
        ["/a/ia", "/b/ib"]
    );
}

#[test]
fn constant_from_a_shared_module() {
    let c = format!(
        "package com.x;\nimport com.shared.Paths;\n{}",
        controller("Paths.BASE", "Paths.ITEM")
    );
    let paths = format!("package com.shared;\n{PATHS}");
    assert_eq!(
        java_uris(&[
            ("svc/src/main/java/com/x/C.java", &c),
            ("common/src/main/java/com/shared/Paths.java", &paths),
        ]),
        ["/api/items"]
    );
}

#[test]
fn cyclic_constants_stay_unresolved() {
    let paths = r#"public class Paths {
    static final String BASE = ITEM + ITEM;
    static final String ITEM = BASE + BASE;
}"#;
    let c = controller("Paths.BASE", "Paths.ITEM");
    assert_eq!(uris(&[("C", &c), ("Paths", paths)]), ["Paths.ITEM"]);
}

#[test]
fn locator_path_from_a_constant() {
    let root = r#"@Path(Paths.BASE + "/r") public class Root {
    @Path(Paths.ITEM) public Sub sub() { return new Sub(); }
}"#;
    assert_eq!(
        uris(&[
            ("Decoy", DECOY),
            ("Paths", PATHS),
            ("Root", root),
            ("Sub", SUB)
        ]),
        ["/api/r/items/{id}"]
    );
}

#[test]
fn qualified_annotations_are_recognized() {
    let client = r#"@org.springframework.cloud.openfeign.FeignClient("store")
public interface Client { @GetMapping("/x") String x(); }"#;
    assert!(uris(&[("Client", client)]).is_empty());
    let c = r#"@org.springframework.web.bind.annotation.RequestMapping("/api") public class C {
    @org.springframework.web.bind.annotation.PostMapping("/x") public String x() { return ""; }
}"#;
    assert_eq!(uris(&[("C", c)]), ["/api/x"]);
}

#[test]
fn external_constant_defines_a_class_outside_the_project() {
    let external = HashMap::from([
        ("Paths.ITEM".to_string(), "/ext".to_string()),
        ("BASE".to_string(), "/wrong".to_string()),
    ]);
    let c = controller("Paths.BASE", "Paths.ITEM");
    let record = extract_syntactic(&c, "svc/C.java").expect("Java parses");
    assert_eq!(uris_with(vec![record], &external), ["/ext"]);
}

#[test]
fn constants_of_interfaces_enums_and_records() {
    for holder in [
        r#"public interface Paths { String ITEM = "/items", OTHER = "/o"; }"#,
        r#"public enum Paths { A; public static final String ITEM = "/items"; }"#,
        r#"public record Paths(int a) { public static final String ITEM = "/items"; }"#,
        r#"class Holder {} class Paths { static final String ITEM = "/items"; }"#,
    ] {
        let c = controller("\"\"", "Paths.ITEM");
        let files = [("A", DECOY), ("C", c.as_str()), ("Holder", holder)];
        assert_eq!(uris(&files), ["/items"], "{holder}");
    }
}

#[test]
fn nested_classes_with_the_same_name_stay_apart() {
    let api = r#"public class Api {
    static final String ROOT = "/api";
    static class V1 { static class Users { static final String LIST = ROOT + "/v1"; } }
    static class V2 { static class Users { static final String LIST = ROOT + "/v2"; } }
}"#;
    let c = controller("\"\"", "Api.V2.Users.LIST");
    assert_eq!(uris(&[("Api", api), ("C", &c)]), ["/api/v2"]);
}

#[test]
fn numeric_constant_in_a_concatenation() {
    let api = "public interface Api { int VERSION = 2; }";
    let c = controller("\"/v\" + Api.VERSION", "\"/x\"");
    assert_eq!(uris(&[("Api", api), ("C", &c)]), ["/v2/x"]);
}

#[test]
fn package_split_over_two_modules() {
    let c = format!("package com.x;\n{}", controller("Paths.BASE", "Paths.ITEM"));
    let paths = format!("package com.x;\n{PATHS}");
    assert_eq!(
        java_uris(&[
            ("svc/src/main/java/com/x/C.java", &c),
            ("common/src/main/java/com/x/Paths.java", &paths),
        ]),
        ["/api/items"]
    );
}

#[test]
fn equally_near_classes_that_disagree_stay_unresolved() {
    let c = format!("package com.x;\n{}", controller("\"\"", "Paths.ITEM"));
    let paths =
        |v: &str| format!("package com.x;\npublic interface Paths {{ String ITEM = \"{v}\"; }}");
    let (a, b) = (paths("/a"), paths("/b"));
    assert_eq!(
        java_uris(&[
            ("c/com/x/C.java", &c),
            ("a/com/x/Paths.java", &a),
            ("b/com/x/Paths.java", &b),
        ]),
        ["Paths.ITEM"]
    );
}

#[test]
fn mapping_paths_with_one_value_give_one_endpoint() {
    let c = controller("\"\"", "{Paths.ITEM, \"/items\"}");
    assert_eq!(uris(&[("C", &c), ("Paths", PATHS)]), ["/items"]);
}

#[test]
fn external_constant_inside_a_project_constant() {
    let external = HashMap::from([("Ext.BASE".to_string(), "/ext".to_string())]);
    let paths = r#"public interface Paths { String FULL = Ext.BASE + "/x"; }"#;
    let c = controller("\"\"", "Paths.FULL");
    let records = [("svc/C.java", c.as_str()), ("svc/Paths.java", paths)]
        .map(|(path, code)| extract_syntactic(code, path).expect("Java parses"));
    assert_eq!(uris_with(records.into(), &external), ["/ext/x"]);
}

#[test]
fn comments_and_parentheses_in_path_expressions() {
    let paths = r#"public class Paths {
    @interface Doc { String BASE = "/doc"; }
    static final String BASE = "/api"; // root
    static final String USERS = BASE // root, "x"
        + ("/users" + "/v" + 1);
    static final int NEXT = 1 + 1;
}"#;
    let c = controller(
        "(Paths.BASE + \"/c\")",
        "{Paths.USERS, /* a, b */ \"/b\", // old, \"/z\"\n}",
    );
    assert_eq!(
        uris(&[("C", &c), ("Paths", paths)]),
        ["/api/c/api/users/v1", "/api/c/b"]
    );
    let c = controller("\"/v\" + Paths.NEXT", "\"/x\"");
    assert_eq!(uris(&[("C", &c), ("Paths", paths)]), ["/x"]);
}

#[test]
fn located_type_is_found_by_declaration_not_file_name() {
    let sub = r#"@GET @Path("/leaf") public String leaf() { return null; }"#;
    let nested = format!(
        "package com.api;\npublic class Resources {{ public static class Users {{ {sub} }} }}"
    );
    let second = format!("package com.x;\npublic class Other {{}}\nclass Sub {{ {sub} }}");
    let root = r#"package com.x;
import com.api.Resources.*;
@Path("/r") public class Root {
    @Path("/users") public Users users() { return null; }
    @Path("/sub") public Sub sub() { return null; }
}"#;
    // Same type in another service: not reachable, keeps its own URI.
    let mut found = java_uris(&[
        ("a/src/com/x/Root.java", root),
        ("a/src/com/api/Resources.java", &nested),
        ("a/src/com/x/Other.java", &second),
        ("b/src/com/x/Other.java", &second),
    ]);
    found.sort();
    assert_eq!(found, ["/leaf", "/r/sub/leaf", "/r/users/leaf"]);
}
