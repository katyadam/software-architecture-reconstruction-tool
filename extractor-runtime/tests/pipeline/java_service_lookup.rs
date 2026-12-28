//! Hosts from Spring's service lookups (`choose`, `getInstances`) and URLs from helper methods.
use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use java_extractor::extraction::extract_syntactic;

/// Targets of the REST calls in `files`, given as (path, code).
pub(crate) fn targets(files: &[(&str, &str)]) -> Vec<String> {
    let records = files
        .iter()
        .map(|(path, code)| extract_syntactic(code, path).expect("extraction should succeed"))
        .collect();
    let consts = PerFileModuleConsts::default();
    let ir = evaluate(
        &build_project_ir(records),
        &HashMap::new(),
        &HashMap::new(),
        &consts,
    );
    ir.restcalls.into_iter().map(|rc| rc.target_uri).collect()
}

/// A client whose `call` sends to `url` after the statements `before`.
fn client(url: &str, before: &str, members: &str) -> String {
    format!(
        r#"package p;
class Client {{
    private static final String ID = "shop";
    private RestTemplate rest;
    private LoadBalancerClient balancer;
    private DiscoveryClient discovery;
    private Registry registry;
    private boolean lookup;
    private String host;
    Object call(String id) {{ {before} return rest.getForObject({url}, X.class); }}
    {members}
}}
"#
    )
}

fn targets_of(url: &str, before: &str, members: &str) -> Vec<String> {
    targets(&[("svc/Client.java", &client(url, before, members))])
}

const FORMAT: &str = r#"String.format("http://%s:%s/c/", i.getHost(), i.getPort())"#;

#[test]
fn lookup_id_is_the_host() {
    for (before, url, expected) in [
        (
            r#"ServiceInstance i = balancer.choose("SHOP");"#,
            r#""http://" + i.getHost() + ":" + i.getPort() + "/c/" + id"#,
            "http://SHOP:{i.getPort()}/c/{id}",
        ),
        (
            r#"var i = this.balancer.choose(ID); String url = "http://" + i.getHost() + "/c/" + id;"#,
            "url",
            "http://shop/c/{id}",
        ),
        (
            r#"List<ServiceInstance> all = discovery.getInstances("shop"); String url = all.get(0).getUri().toString() + "/c";"#,
            "url",
            "http://shop/c",
        ),
        (
            "",
            r#"discovery.getInstances("shop").stream().findFirst().get().getUri() + "/c""#,
            "http://shop/c",
        ),
        (
            "ServiceInstance i = balancer.choose(id);",
            r#"i.getUri() + "/c""#,
            "http://{i}/c",
        ),
        (
            r#"ServiceInstance i = balancer.choose("shop");"#,
            r#"String.format("http://%s:%s/c/%s", i.getHost(), i.getPort(), id)"#,
            "http://shop:{$value}/c/{id}",
        ),
        (
            r#"ServiceInstance i = balancer.choose("shop");"#,
            r#"("http://" + i.getHost()) + String.format("%s", "/c/" + id)"#,
            "http://shop/c/{id}",
        ),
        (
            r#"ServiceInstance i = balancer.choose("shop"); String url = "http://" + i.getUri().getHost() + "/c";"#,
            "url",
            "http://shop/c",
        ),
        (
            r#"URI uri = balancer.choose("shop").getUri(); String url = uri.toString() + "/c";"#,
            "url",
            "http://shop/c",
        ),
    ] {
        assert_eq!(targets_of(url, before, ""), [expected], "{before} {url}");
    }
}

#[test]
fn receiver_type_decides() {
    let call = client(
        r#"i.getUri() + "/c""#,
        r#"ServiceInstance i = registry.choose("shop");"#,
        "",
    );
    let sub = "package p;\ninterface Registry extends LoadBalancerClient {}\n";
    let other = "package p;\nclass Registry {}\n";
    let run = |registry| targets(&[("svc/Client.java", &call), ("svc/Registry.java", registry)]);
    assert_eq!(run(sub), ["http://shop/c"]);
    assert_eq!(run(other), ["{i.getUri()}/c"]);
}

#[test]
fn helper_method_gives_every_branch() {
    let looked_up = r#"ServiceInstance i = balancer.choose("shop");"#;
    let concat = r#""http://" + i.getHost() + "/c/""#;
    for (body, expected) in [
        // The configured host is unknown and serves the same path: no second target.
        (
            format!(
                r#"String url; if (lookup) {{ {looked_up} url = {FORMAT}; }} else {{ url = String.format("http://%s/c/", host); }} return url;"#
            ),
            vec!["http://shop:{value}/c/{id}"],
        ),
        (
            format!(r#"if (lookup) {{ {looked_up} return {concat}; }} return "http://" + host + "/c/";"#),
            vec!["http://shop/c/{id}"],
        ),
        (
            format!(
                r#"if (lookup) {{ {looked_up} return {concat}; }} else {{ return "http://" + host + "/c/"; }}"#
            ),
            vec!["http://shop/c/{id}"],
        ),
        (
            format!(r#"if (lookup) {{ return null; }} {looked_up} return {concat};"#),
            vec!["http://shop/c/{id}"],
        ),
        (
            r#"if (lookup) return "http://a/c/"; if (host == null) return "http://b/c/"; return "http://d/c/";"#
                .to_string(),
            vec!["http://a/c/{id}", "http://b/c/{id}", "http://d/c/{id}"],
        ),
        (
            r#"if (lookup) { this.host = host; return "http://a/c/"; } return "http://" + host + "/d/";"#
                .to_string(),
            vec!["http://a/c/{id}", "http://{host}/d/{id}"],
        ),
        (
            r#"return "http://" + ID + "/c/";"#.to_string(),
            vec!["http://shop/c/{id}"],
        ),
        ("return url();".to_string(), vec!["{url()}{id}"]),
        ("return other();".to_string(), vec!["{url()}{id}"]),
    ] {
        let members = format!("String url() {{ {body} }} String other() {{ return url(); }}");
        assert_eq!(targets_of("url() + id", "", &members), expected, "{body}");
    }
}

/// Another branch to an unknown host stays when no known host has the same path.
#[test]
fn unknown_host_with_another_path_stays() {
    let body = r#"if (lookup) return "http://a/c/"; return String.format("http://%s/d/", host);"#;
    let got = targets_of("url() + id", "", &format!("String url() {{ {body} }}"));
    assert_eq!(got, ["http://a/c/{id}", "http://{host}/d/{id}"]);
}

/// Methods with the same header in one file keep their own bodies.
#[test]
fn helper_of_the_calling_class() {
    let class = |name: &str| {
        format!(
            r#"class {name} {{ RestTemplate rest; Object call{name}() {{ return rest.getForObject(url(), X.class); }} String url() {{ return "http://{name}/c"; }} }}"#
        )
    };
    let code = format!("package p;\n{}\n{}\n", class("a"), class("b"));
    // The same header elsewhere is another method.
    let other = "package p;\nclass Z { Object url() { return \"http://z/c\"; } }\n";
    let got = targets(&[("svc/A.java", &code), ("svc/Z.java", other)]);
    assert_eq!(got, ["http://a/c", "http://b/c"]);
}

/// Every branch doubles the values of `url`; without a bound this needs 2^60 of them.
#[test]
fn many_branches_stay_bounded() {
    let body = format!(
        "String url = \"http://a/c\"; {} return url;",
        "if (lookup) url = url + \"/d\"; ".repeat(60)
    );
    let got = targets_of("url()", "", &format!("String url() {{ {body} }}"));
    assert!(!got.is_empty() && got.iter().all(|uri| uri.starts_with("http://a/c")));
}

/// Each of two equal methods calls the helper of its own class.
#[test]
fn equal_callers_of_two_classes() {
    let class = |name: &str| {
        format!(
            r#"class {name} {{ RestTemplate rest; Object call() {{ return rest.getForObject(url(), X.class); }} String url() {{ return "http://{name}/c"; }} }}"#
        )
    };
    let code = format!("package p;\n{}\n{}\n", class("a"), class("b"));
    assert_eq!(
        targets(&[("svc/A.java", &code)]),
        ["http://a/c", "http://b/c"]
    );
}

/// Whichever of two equal implementations runs, the URL is the same.
#[test]
fn equal_implementations_of_an_interface() {
    let code = r#"package p; interface Conf { String url(); }
        class One implements Conf { public String url() { return "http://a/c"; } }
        class Two implements Conf { public String url() { return "http://a/c"; } }
        class Go { RestTemplate rest; Conf conf;
            Object go() { return rest.getForObject(conf.url(), X.class); } }"#;
    assert_eq!(targets(&[("svc/A.java", code)]), ["http://a/c"]);
}

/// Both can get the argument of a call on the interface.
#[test]
fn argument_for_equal_implementations() {
    let class = |name: &str| {
        format!(
            "class {name} implements Sender {{ RestTemplate rest; public void emit(String host) {{ rest.getForObject(\"http://\" + host + \"/c\", X.class); }} }}\n"
        )
    };
    let code = format!(
        "package p; interface Sender {{ void emit(String host); }}\n{}{}class Go {{ Sender sender; void go() {{ sender.emit(\"a\"); }} }}",
        class("One"),
        class("Two")
    );
    let got = targets(&[("svc/A.java", &code)]);
    assert_eq!(got, ["http://a/c", "http://a/c"]);
}

/// An anonymous class calls the method that the class around it inherits.
#[test]
fn inherited_helper_with_a_twin() {
    let code = r#"package p; class Other { String url() { return "http://a/c"; } }
        class Base { String url() { return "http://a/c"; } }
        class Go extends Base { RestTemplate rest; void go() { run(new Runnable() {
            public void run() { rest.getForObject(url(), X.class); } }); } }"#;
    assert_eq!(targets(&[("svc/A.java", code)]), ["http://a/c"]);
}

/// The initialiser of a class in a method calls the helper of that class, not the one around it.
#[test]
fn initializer_of_a_local_class() {
    let code = r#"package p; class A { RestTemplate rest; String url() { return "http://a/c"; }
        void go() { rest.getForObject("http://c/c", X.class); class Job { String url() { return "http://b/c"; }
            Object got = rest.getForObject(url(), X.class); } } }"#;
    let got = targets(&[("svc/A.java", code)]);
    assert_eq!(got, ["http://c/c", "{url()}"]);
}

/// The name `toString` alone does not say whose text it is.
#[test]
fn text_of_an_unrelated_method_stays_out() {
    let code = client(
        r#""http://a/c/" + key"#,
        "String key = UUID.randomUUID().toString();",
        "",
    );
    let other = r#"package p; class Trace { String span; public String toString() { return "[Trace: " + span + "]"; } }"#;
    let got = targets(&[("svc/Client.java", &code), ("svc/Trace.java", other)]);
    assert_eq!(got, ["http://a/c/{key}"]);
}
