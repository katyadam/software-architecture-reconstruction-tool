//! Clients that Spring's `@Bean` methods make, and the root uri of a `RestTemplateBuilder`.
use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::pass_module::PerFileModuleConsts,
    placeholders::{bind_configuration, scopes_in_memory},
};

const BETA: &str = r#"@Bean WebClient betaClient() { return WebClient.create("http://beta"); }"#;
const GAMMA: &str = r#"@Bean WebClient gammaClient() { return WebClient.create("http://gamma"); }"#;

/// The targets of the class body `user` in the module `a`, which uses the module `lib`. `beans`: the
/// body of a class at that path.
fn found(user: &str, (path, beans): (&str, &str)) -> Vec<String> {
    let pom = "<project><artifactId>a</artifactId><dependencies><dependency><artifactId>lib</artifactId></dependency></dependencies></project>";
    let other = |name: &str| format!("<project><artifactId>{name}</artifactId></project>");
    let files = [
        ("a/pom.xml", pom.to_string()),
        ("lib/pom.xml", other("lib")),
        ("b/pom.xml", other("b")),
        (
            "a/src/main/resources/application.yml",
            "u: http://beta".into(),
        ),
        ("a/src/main/java/A.java", format!("class A {{ {user} }}")),
        (path, format!("@Configuration class Conf {{ {beans} }}")),
    ]
    .map(|(path, text)| (path.to_string(), text));
    let scopes = scopes_in_memory(&files);
    let records = files.iter();
    let records = records.filter_map(|(path, text)| dispatch_syntactic(text, path).unwrap());
    let mut records: Vec<_> = records.collect();
    bind_configuration(&mut records, &scopes);
    let consts = PerFileModuleConsts::default();
    let ir = evaluate(
        &build_project_ir(records),
        &HashMap::new(),
        &HashMap::new(),
        &consts,
    );
    ir.restcalls
        .into_iter()
        .map(|call| call.target_uri)
        .collect()
}

/// The same with the beans in the module `a`, for a constructor with the parameter `client`.
fn injected(client: &str, beans: &str) -> String {
    let name = client.rsplit(' ').next().unwrap();
    let user = format!(
        r#"final WebClient c; A({client}) {{ this.c = {name}; }} void go() {{ c.get().uri("/x"); }}"#
    );
    found(&user, ("a/src/main/java/Conf.java", beans)).join(" ")
}

#[test]
fn the_bean_that_is_injected() {
    let primary = BETA.replace("@Bean", "@Bean @Primary");
    let named = BETA.replace(
        "@Bean",
        r#"@Bean(name = {"shop", "s"}, destroyMethod = "x")"#,
    );
    for (client, beans) in [
        ("WebClient x", BETA.to_string()),
        ("WebClient betaClient", format!("{BETA} {GAMMA}")),
        (r#"@Qualifier("betaClient") WebClient gammaClient"#, format!("{GAMMA} {BETA}")),
        ("WebClient gammaClient", format!("{GAMMA} {primary}")),
        (r#"@Named("betaClient") WebClient x"#, format!("{BETA} {}", GAMMA.replace("@Bean", "@Bean @Primary"))),
        ("@Lb WebClient betaClient", format!("{} {}", BETA.replace("@Bean", "@Bean @Lb"), GAMMA.replace("@Bean", "@Bean @Lb"))),
        ("@LoadBalanced WebClient x", format!("{GAMMA} {}", BETA.replace("@Bean", r#"@Bean @Qualifier("s") @LoadBalanced"#))),
        ("WebClient s", format!("{named} {GAMMA}")),
        ("WebClient x", r#"@Bean WebClient x(WebClient.Builder b, @Value("${u}") String u) { b.filter((r, n) -> { return n.go(r); }); return b.baseUrl(u).build(); }"#.into()),
    ] {
        assert_eq!(injected(client, &beans), "http://beta/x", "{client} {beans}");
    }
}

#[test]
fn no_base_if_the_bean_is_not_clear() {
    let choice = r#"@Bean WebClient x() { if (f) { return WebClient.create("http://gamma"); } return WebClient.create("http://beta"); }"#;
    for (client, beans) in [
        ("WebClient x", format!("{BETA} {GAMMA}")),
        (
            "@Qualifier(Names.BETA) WebClient betaClient",
            format!("{BETA} {GAMMA}"),
        ),
        (
            "WebClient betaClient",
            format!("{BETA} {}", GAMMA.replace("gammaC", "betaC")),
        ),
        (
            "@Qualifier(N.G) WebClient x",
            format!("{} {GAMMA}", BETA.replace("@Bean", "@Bean @Qualifier(N.B)")),
        ),
        ("@Shop WebClient x", BETA.into()),
        (
            "@Lb WebClient x",
            format!(
                "{} {}",
                BETA.replace("@Bean", "@Bean @Lb"),
                GAMMA.replace("@Bean", "@Bean @Lb")
            ),
        ),
        ("WebClient x", choice.into()),
        (
            "WebClient x",
            "@Bean WebClient x(Props p) { return WebClient.create(p.url()); }".into(),
        ),
        ("WebClient x", BETA.replace("@Bean", "")),
    ] {
        assert_eq!(injected(client, &beans), "/x", "{client} {beans}");
    }
}

#[test]
fn only_beans_of_the_module_and_its_libraries() {
    let user = r#"@Autowired WebClient c; void go() { c.get().uri("/x"); }"#;
    for (path, target) in [
        ("a/src/main/java/Conf.java", "http://beta/x"),
        ("lib/src/main/java/Conf.java", "http://beta/x"),
        ("b/src/main/java/Conf.java", "/x"),
        ("a/src/test/java/Conf.java", "/x"),
    ] {
        assert_eq!(found(user, (path, BETA)), [target], "{path}");
    }
}

#[test]
fn only_fields_that_ask_for_a_client() {
    let go = r#"void go() { c.get().uri("/x"); }"#;
    for (field, target) in [
        ("@Autowired WebClient c;", "http://beta/x"),
        ("WebClient c;", "/x"),
        ("@NonNull WebClient c;", "/x"),
        (r#"@Autowired @Qualifier("other") WebClient b, c;"#, "/x"),
        (
            "@Autowired WebClient c; @PostConstruct void init() { c = make(); }",
            "/x",
        ),
    ] {
        let got = found(
            &format!("{field} {go}"),
            ("a/src/main/java/Conf.java", BETA),
        );
        assert_eq!(got, [target], "{field}");
    }
}

#[test]
fn each_builder_keeps_its_own_base() {
    let beans = "@Bean @LoadBalanced WebClient.Builder b() { return WebClient.builder().baseUrl(\"http://gamma\"); }";
    let user = r#"final WebClient c; A(WebClient.Builder b) { this.c = b.baseUrl("http://beta").build(); } void go() { c.get().uri("/x"); }"#;
    assert_eq!(
        found(user, ("a/src/main/java/Conf.java", beans)),
        ["http://beta/x"]
    );
}

#[test]
fn root_uri_of_a_rest_template() {
    let bean = r#"@Bean RestTemplate r(RestTemplateBuilder b) { return b.rootUri("http://beta").build(); }"#;
    for (make, beans) in [
        ("A(RestTemplate r) { this.r = r; }", bean),
        (
            r#"A(RestTemplateBuilder b) { this.r = b.rootUri("http://beta").build(); }"#,
            "",
        ),
        (
            r#"A() { this.r = new RestTemplateBuilder().rootUri("http://beta").build(); }"#,
            "",
        ),
    ] {
        let user = format!(
            r#"final RestTemplate r; {make} void go() {{ r.getForObject("/x", X.class); r.getForObject("http://c/x", X.class); }}"#
        );
        let got = found(&user, ("a/src/main/java/Conf.java", beans));
        assert_eq!(got, ["http://beta/x", "http://c/x"], "{make}");
    }
    // The builder itself does not change.
    let user = r#"final RestTemplate r; final RestTemplate s; A(RestTemplateBuilder b) { this.r = b.rootUri("http://beta").build(); this.s = b.build(); }
        void go() { s.getForObject("/x", X.class); }"#;
    assert_eq!(found(user, ("a/src/main/java/Conf.java", "")), ["/x"]);
}
