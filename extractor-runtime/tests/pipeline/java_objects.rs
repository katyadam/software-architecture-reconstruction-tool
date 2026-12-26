//! Fields that get their value from the arguments of `new` (#308).

use super::python_attributes::evaluated;

const FIELDS: &str = "RestTemplate rest; KafkaTemplate<String, String> kafka;";
const CLASS: &str =
    "class S { <F> private final String base; S(String base) { this.base = base; } <USE> }";

/// The targets and topics of `code`, where `<USE>` is a method that uses the field `base`.
fn found(code: &str, others: &[(&str, &str)]) -> [Vec<String>; 2] {
    let url = "void load() { rest.getForObject(base + \"/items\", String.class); }";
    let topic = "void load() { kafka.send(base, \"m\"); }";
    [url, topic].map(|method| {
        let code = code.replace("<USE>", method).replace("<F>", FIELDS);
        let code =
            format!("package a;\nimport org.springframework.kafka.core.KafkaTemplate;\n{code}");
        let mut files = vec![("svc/S.java", code.as_str())];
        files.extend(others);
        let ir = evaluated(&files);
        let urls = ir.restcalls.into_iter().map(|call| call.target_uri);
        let edges = ir.message_edges.into_iter().map(|e| e.destination);
        let mut found: Vec<_> = urls.chain(edges).collect();
        found.sort();
        found
    })
}

fn check(code: &str, values: &[&str]) {
    let [urls, topics] = found(code, &[]);
    let expected: Vec<_> = values.iter().map(|v| format!("{v}/items")).collect();
    assert_eq!(urls, expected, "{code}");
    let topics: Vec<_> = topics.iter().filter(|t| *t != "base").collect();
    let known: Vec<_> = values.iter().filter(|v| **v != "{base}").collect();
    assert_eq!(topics.len(), known.len(), "{code}: {topics:?}");
    assert!(
        topics.iter().zip(known).all(|(a, b)| a == b),
        "{code}: {topics:?}"
    );
}

fn main(body: &str) -> String {
    format!("{CLASS} class M {{ String u; void go(String p) {{ {body} }} }}")
}

#[test]
fn arguments_of_new() {
    for (code, values) in [
        (main("new S(\"beta\").load();"), &["beta"][..]),
        (main("new S(\"be\" + \"ta\").load();"), &["beta"]),
        (main("String x = \"beta\"; new S(x).load();"), &["beta"]),
        (
            main("new S(\"a\").load(); new S(\"b\").load();"),
            &["a", "b"],
        ),
        (main("new S(\"a\").load(); new S(\"a\").load();"), &["a"]),
        (
            main("")
                + " class F { static S of(String x) { return new S(x); } void go() { of(\"beta\"); } }",
            &["beta"],
        ),
        (
            main("") + " class F { @Bean S s() { return new S(\"beta\"); } }",
            &["beta"],
        ),
        (
            main("")
                + " class O { S s; O(String x) { s = new S(x); } } class N { O o = new O(\"beta\"); }",
            &["beta"],
        ),
        (
            main("") + " enum E { A(\"x\"); E(String b) {} }",
            &["{base}"],
        ),
        (main("new S(p).load();"), &["{base}"]),
        (main("new S(u).load();"), &["{base}"]),
        (main("new S(p + \"x\").load();"), &["{base}"]),
        (main("new S(\"http://localhost:80\").load();"), &["{base}"]),
        (main("new S(\"http://me:pw/x@beta\").load();"), &["{base}"]),
    ] {
        check(&code, values);
    }
}

#[test]
fn constructors() {
    let with = |constructors: &str, call: &str| {
        format!("class S {{ <F> String base; {constructors} <USE> }} class M {{ S s = {call}; }}")
    };
    for (constructors, call, values) in [
        (
            "S() { this(\"beta\"); } S(String b) { base = b; }",
            "new S()",
            &["beta"][..],
        ),
        (
            "S(String a, String b) { base = a + \"-\" + b; }",
            "new S(\"x\", \"y\")",
            &["x-y"],
        ),
        (
            "S(int n) { base = \"n\"; } S(String b) { base = b; }",
            "new S(\"beta\")",
            &["beta"],
        ),
        (
            "S(String b) { base = b; } S(String b, int n) { }",
            "new S(\"beta\", 1)",
            &["{base}"],
        ),
        (
            "S(Object b) { } S(String b) { base = b; }",
            "new S(\"beta\")",
            &["{base}"],
        ),
        (
            "S(String b) { if (b == null) { base = \"x\"; } else { base = b; } }",
            "new S(\"beta\")",
            &["{base}"],
        ),
        ("S(String base) { }", "new S(\"beta\")", &["{base}"]),
        (
            "S(String b) { base = b; } void set(String b) { base = b; }",
            "new S(\"beta\")",
            &["{base}"],
        ),
        (
            "S(String b) { base = b; } void use(String base) { base = base + 1; }",
            "new S(\"beta\")",
            &["beta"],
        ),
    ] {
        check(&with(constructors, call), values);
    }
    let parent = "class P { protected String base; P(String b) { base = b; } }";
    let child =
        "class S extends P { <F> S() { super(\"beta\"); } <USE> } class M { S s = new S(); }";
    check(&format!("{parent} {child}"), &["beta"]);
    let hidden = parent.replace("protected", "private");
    let child = child.replace("<F>", "<F> String base;");
    check(&format!("{hidden} {child}"), &["{base}"]);
}

#[test]
fn generated_constructors() {
    let maker = "class M { S s = new S(\"beta\"); }";
    let field = "private final String base;";
    for (class, values) in [
        (
            format!("@RequiredArgsConstructor class S {{ <F> {field} <USE> }}"),
            &["beta"][..],
        ),
        (
            format!("@Value class S {{ static final String X = \"x\"; {field} static <USE> }}")
                .replace("static <USE>", "<F> <USE>"),
            &["{base}"],
        ),
        (
            "@AllArgsConstructor class S { private String base; static int n; static <F> <USE> }"
                .replace(
                    "static <F>",
                    "static RestTemplate rest; static KafkaTemplate<String, String> kafka;",
                ),
            &["beta"],
        ),
        (
            "@Data class S { <F> private String base; <USE> }".to_string(),
            &["{base}"],
        ),
    ] {
        check(&format!("{class} {maker}"), values);
    }
}

#[test]
fn only_the_class_that_the_file_sees() {
    let user = "package b; import a.S; class N { S s = new S(\"beta\"); }";
    let other = "package b; class S { S(String b) {} } class N { S s = new S(\"beta\"); }";
    let class = format!("public {CLASS}");
    for (path, code, expected) in [
        ("svc/b/N.java", user, "beta/items"),
        ("svc/b/N.java", other, "{base}/items"),
        ("svc/src/test/java/b/N.java", user, "{base}/items"),
    ] {
        assert_eq!(
            found(&class, &[(path, code)])[0],
            [expected],
            "{path} {code}"
        );
    }
}

#[test]
fn argument_and_object_of_one_call() {
    let class = "class S { RestTemplate rest; String base; S(String b) { base = b; } String url(String p) { return base + p; } void load(String p) { rest.getForObject(url(p), String.class); } }";
    let code = format!(
        "package a; {class} class M {{ S s = new S(\"http://a\"); S t = new S(\"http://b\"); void go() {{ s.load(\"/x\"); t.load(\"/y\"); }} }}"
    );
    let ir = evaluated(&[("svc/S.java", &code)]);
    let mut urls: Vec<_> = ir.restcalls.into_iter().map(|c| c.target_uri).collect();
    urls.sort();
    assert_eq!(urls, ["http://a/x", "http://b/y"]);
}

#[test]
fn values_that_do_not_belong_to_the_field() {
    let twice =
        "class S { <F> private String base = \"a\"; S() { } S(String b) { base = b; } <USE> }";
    let parent = "class P { protected String base; P(String b) { base = b; } }";
    let hiding = "class S extends P { <F> String base; S() { super(\"p\"); } <USE> }";
    let load = "class S { <F> String base; S(String b) { base = b; } <USE> }";
    for (code, values) in [
        (
            format!("{twice} class M {{ S a = new S(); S b = new S(\"b\"); }}"),
            &["a", "b"][..],
        ),
        (
            format!("{parent} {hiding} class M {{ S s = new S(); }}"),
            &["{base}"],
        ),
        // Runs on neither, but on the object of the subclass that does not override it.
        (
            format!(
                "{load} class T extends S {{ T(String b) {{ super(b); }} void load() {{ }} }} class U extends T {{ U(String b) {{ super(b); }} }} class M {{ S s = new U(\"u\"); S t = new S(\"s\"); }}"
            ),
            &["s"],
        ),
        (
            format!(
                "{load} class T extends S {{ T(String b) {{ super(b); }} void load(int n) {{ }} }} class M {{ S s = new T(\"t\"); }}"
            ),
            &["t"],
        ),
        (
            format!(
                "{load} class T extends S {{ static final String K = \"k\"; String c = K; T() {{ super(\"t\"); }} }} class M {{ S s = new T(); }}"
            ),
            &["t"],
        ),
        (
            format!(
                "{} class M {{ S s = new S(); }}",
                twice.replace("\"a\"", "K + \"a\"; static final String K = \"k\"")
            ),
            &["ka"],
        ),
        (
            format!(
                "{} class M {{ S s = new S(\"b\"); }}",
                load.replace(
                    "<USE>",
                    "<USE> void set(String[] l) { for (String base : l) { } base = l[0]; }"
                )
            ),
            &["{base}"],
        ),
        // The framework makes one too.
        (
            format!("@Component {load} class T extends S {{ T(String b) {{ super(b); }} }}"),
            &["{base}"],
        ),
        // Which `of` runs on which object is not known.
        (
            format!(
                "{load} class F {{ String h; F(String h) {{ this.h = h; }} S of(String p) {{ return new S(h + p); }} }} class M {{ void go() {{ new F(\"a\").of(\"x\"); new F(\"b\").of(\"y\"); }} }}"
            ),
            &["{base}"],
        ),
    ] {
        check(&code, values);
    }
}

#[test]
fn secrets_stay_out() {
    for (constructor, call, expected) in [
        (
            "S(String b, String token) { base = b + \"/a?k=\" + token; }",
            "new S(\"http://beta:80\", \"S3CRET\")",
            "http://beta:80/a?k={value}/items",
        ),
        (
            "S(String b) { base = b; }",
            "new S(\"http://me:S3CRET@beta:80\")",
            "http://beta:80/items",
        ),
        (
            "S(String b) { base = b; }",
            "new S(\"http://me:S3CRET@beta\")",
            "http://beta/items",
        ),
        (
            "static final String API_TOKEN = \"S3CRET\"; S(String b, String k) { base = b + \"/\" + k; }",
            "new S(\"http://beta:80\", S.API_TOKEN)",
            "http://beta:80/{value}/items",
        ),
    ] {
        let code = format!(
            "class S {{ <F> String base; {constructor} <USE> }} class M {{ S s = {call}; }}"
        );
        assert_eq!(found(&code, &[])[0], [expected], "{code}");
    }
}

#[test]
fn field_of_an_anonymous_class_hides_the_one_around_it() {
    let code = "class Job { protected String base; } class S { <F> String base; S(String b) { base = b; } Job job() { return new Job() { <USE> }; } } class M { S s = new S(\"o\"); }";
    check(code, &["{base}"]);
}
