//! Mappings that a Feign client inherits (#124).
use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use java_extractor::extraction::extract_syntactic;

const CLIENT: &str = r#"package a; @FeignClient("beta") interface C extends Api { }"#;

/// `file method target` of every REST call, each in `s/<package>/<index>.java`.
fn calls(files: &[&str]) -> Vec<String> {
    let records = files.iter().enumerate().map(|(i, code)| {
        let package = code.split([' ', ';']).nth(1).unwrap();
        extract_syntactic(code, &format!("s/{package}/{i}.java")).unwrap()
    });
    let ir = build_project_ir(records.collect());
    let (none, modules) = (HashMap::new(), PerFileModuleConsts::default());
    let calls = evaluate(&ir, &none, &HashMap::new(), &modules).restcalls;
    let mut calls: Vec<String> = calls
        .iter()
        .map(|c| format!("{} {:?} {}", c.file_path, c.http_method, c.target_uri))
        .collect();
    calls.sort();
    calls
}

#[test]
fn parent_in_scope_gives_its_mappings() {
    let api = |package: &str| {
        format!(
            r#"package {package}; @RequestMapping("/api") interface Api {{ @GetMapping("/items") String x(); }}"#
        )
    };
    let decoy = r#"package z; interface Api { @GetMapping("/z") String x(); }"#;
    for (package, client) in [
        ("a", CLIENT.to_string()),
        ("k", CLIENT.replace("a; ", "a; import k.Api; ")),
        ("k", CLIENT.replace("a; ", "a; import k.*; ")),
        ("k", CLIENT.replace("Api", "k.Api")),
    ] {
        let got = calls(&[&client, &api(package), decoy]);
        assert_eq!(got, ["s/a/0.java GET http://beta/api/items"], "{client}");
    }
    // From a library, or no client.
    let foreign = CLIENT.replace("a; ", "a; import lib.*; ");
    assert!(calls(&[&foreign, &api("k")]).is_empty());
    let plain = CLIENT.replace(r#"@FeignClient("beta")"#, "");
    assert!(calls(&[&plain, &api("a")]).is_empty());
}

#[test]
fn nearest_mapping_and_prefix_count() {
    let generic = r#"package a; interface Api<ID> extends Top { @GetMapping("/no/{id}") String x(ID id); @GetMapping("/two") String x(); }"#;
    let top = r#"package a; @RequestMapping("/top") interface Top { @GetMapping("/no") String x(); @PostMapping("/three") String y(@RequestParam(name = "n", required = false) String n); }"#;
    let client = r#"package a; @FeignClient(name = "beta", path = "/p") @RequestMapping("/c") interface C extends Api<Long> { @GetMapping("/one/{id}") String x(Long id); }"#;
    assert_eq!(
        calls(&[client, generic, top]),
        [
            "s/a/0.java GET http://beta/p/c/one/{id}",
            "s/a/0.java GET http://beta/p/c/two",
            "s/a/0.java POST http://beta/p/top/three",
        ]
    );
}

#[test]
fn prefix_of_the_parent_counts_for_the_client() {
    let api = r#"package a; @RequestMapping("/api") interface Api { }"#;
    let client = CLIENT.replace("{ }", r#"{ @GetMapping("/own") String x(); }"#);
    let got = calls(&[&client, api]);
    assert_eq!(got, ["s/a/0.java GET http://beta/api/own"]);
}

#[test]
fn constants_are_read_where_they_are_written() {
    let api = r#"package k; interface Api extends Base { String P = "/api"; @GetMapping(P + V + Paths.ITEMS) String x(); }"#;
    let base = r#"package k; interface Base { String V = "/v1"; }"#;
    let paths = r#"package k; interface Paths { String ITEMS = "/items"; }"#;
    let other = r#"package a; interface Paths { String ITEMS = "/no"; }"#;
    let client = CLIENT.replace("a; ", "a; import k.Api; ");
    let got = calls(&[&client, api, base, paths, other]);
    assert_eq!(got, ["s/a/0.java GET http://beta/api/v1/items"]);
}

#[test]
fn client_as_parent_keeps_its_own_host() {
    let parent =
        r#"package a; @FeignClient("gamma") interface Api { @GetMapping("/x") String x(); }"#;
    assert_eq!(
        calls(&[CLIENT, parent]),
        [
            "s/a/0.java GET http://beta/x",
            "s/a/1.java GET http://gamma/x"
        ]
    );
}

#[test]
fn cycles_and_many_ways_end() {
    let api = r#"package a; interface Api extends C, L0, R0 { @GetMapping("/x") String x(); }"#;
    let mut files = vec![CLIENT.to_string(), api.to_string()];
    for i in 0..40 {
        for side in ["L", "R"] {
            let next = i + 1;
            files.push(format!(
                "package a; interface {side}{i} extends L{next}, R{next} {{ }}"
            ));
        }
    }
    files.push(r#"package a; interface L40 { @GetMapping("/y") String y(); }"#.to_string());
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let expected = [
        "s/a/0.java GET http://beta/x",
        "s/a/0.java GET http://beta/y",
    ];
    assert_eq!(calls(&files), expected);
}
