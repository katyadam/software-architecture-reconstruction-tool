//! The HTTP method of `exchange` in a variable, constant, field or parameter (#315).

use super::python_attributes::evaluated;

const OTHERS: &str = "package p; class Verbs { static final HttpMethod READ = HttpMethod.GET; static final HttpMethod M = HttpMethod.GET; static final String TEXT = \"GET\"; }";

/// Method and target of each call of a class with these members.
fn calls(members: &str) -> Vec<String> {
    let client = format!(
        "package p; import org.springframework.http.*; class Client {{ RestTemplate rest; {members} }}"
    );
    let files = [
        ("svc/Client.java", client.as_str()),
        ("svc/Verbs.java", OTHERS),
    ];
    let calls = evaluated(&files).restcalls.into_iter();
    let mut found: Vec<_> = calls
        .map(|call| format!("{} {}", call.http_method.as_str(), call.target_uri))
        .collect();
    found.sort();
    found
}

/// The methods of `rest.exchange("http://b/x", <argument>, ..)` in `load(HttpMethod p)`.
fn methods(argument: &str, before: &str, members: &str) -> Vec<String> {
    let found = calls(&format!(
        "{members} void load(HttpMethod p) {{ {before} rest.exchange(\"http://b/x\", {argument}, null, X.class); }}"
    ));
    let method = |call: String| call.split_once(' ').unwrap().0.to_string();
    found.into_iter().map(method).collect()
}

fn check(cases: &[(&str, &str, &str, &[&str])]) {
    for (argument, before, members, expected) in cases {
        let found = methods(argument, before, members);
        assert_eq!(found, *expected, "{argument} {before} {members}");
    }
}

#[test]
fn known_method() {
    let put = "HttpMethod verb() { return HttpMethod.PUT; }";
    let branches = "HttpMethod m; if (x) { m = HttpMethod.PUT; } else { m = HttpMethod.GET; }";
    check(&[
        (
            "x ? HttpMethod.PUT : HttpMethod.PATCH",
            "",
            "",
            &["PATCH", "PUT"],
        ),
        ("m", "HttpMethod m = HttpMethod.PUT;", "", &["PUT"]),
        ("m", "var m = HttpMethod.PUT;", "", &["PUT"]),
        ("m", branches, "", &["GET", "PUT"]),
        ("m", "HttpMethod m = verb();", put, &["PUT"]),
        ("verb()", "", put, &["PUT"]),
        ("Verbs.READ", "", "", &["GET"]),
        (
            "HttpMethod.valueOf(T)",
            "",
            "static final String T = \"PUT\";",
            &["PUT"],
        ),
        (
            "same(HttpMethod.PUT)",
            "",
            "HttpMethod same(HttpMethod x) { return x; }",
            &["PUT"],
        ),
        ("HttpMethod.valueOf(\"PUT\")", "", "", &["PUT"]),
        (
            "M",
            "",
            "static final HttpMethod M = HttpMethod.valueOf(\"PUT\");",
            &["PUT"],
        ),
        (
            "this.m",
            "",
            "private final HttpMethod m = HttpMethod.POST;",
            &["POST"],
        ),
        ("p", "", "void go() { load(HttpMethod.PATCH); }", &["PATCH"]),
        (
            "p",
            "",
            "void go() { load(HttpMethod.PATCH); load(HttpMethod.PUT); }",
            &["PATCH", "PUT"],
        ),
        // The name of a variable says nothing.
        (
            "targetMethod",
            "HttpMethod targetMethod = HttpMethod.POST;",
            "",
            &["POST"],
        ),
    ]);
}

#[test]
fn unknown_method_gives_no_call_unless_the_source_mentions_one() {
    let choice =
        "HttpMethod verb(int i) { if (i > 0) return HttpMethod.GET; return HttpMethod.POST; }";
    let text = "String text(int i) { if (i > 0) return \"GET\"; return \"POST\"; }";
    let reset = "private HttpMethod m = HttpMethod.GET; void set(HttpMethod x) { m = x; }";
    check(&[
        ("p", "", "", &[]),
        ("m", "HttpMethod m = HttpMethod.TRACE;", "", &[]),
        ("m", "", reset, &[]),
        // The argument of the helper decides.
        ("verb(0)", "", choice, &[]),
        // Constants of a class that the file does not name.
        ("M", "", "", &[]),
        ("HttpMethod.valueOf(text(1))", "", text, &[]),
        (
            "m",
            "String t = text(1); HttpMethod m = HttpMethod.valueOf(t);",
            text,
            &[],
        ),
        ("HttpMethod.valueOf(TEXT)", "", "", &[]),
        // The passed value decides on the branch.
        (
            "p",
            "if (p == null) p = HttpMethod.GET;",
            "void go() { load(HttpMethod.POST); }",
            &[],
        ),
        // So does the object.
        (
            "x",
            "HttpMethod x = m; if (x == null) x = HttpMethod.GET;",
            "final HttpMethod m; Client(HttpMethod m) { this.m = m; } static void make() { new Client(HttpMethod.POST).load(null); }",
            &[],
        ),
        ("getMethod", "", "", &["GET"]),
        (
            "verb(true)",
            "",
            "HttpMethod verb(boolean p) { return p ? HttpMethod.PUT : HttpMethod.GET; }",
            &[],
        ),
        ("HttpMethod.valueOf(q.getMethod())", "", "", &["GET"]),
    ]);
}

#[test]
fn method_and_url_belong_together() {
    let send = "void send(HttpMethod m, String base, String path) { rest.exchange(base + path, m, null, X.class); }";
    let found = calls(&format!(
        r#"{send} void go() {{ send(HttpMethod.GET, "http://a", "/x"); send(HttpMethod.POST, "http://b", "/y"); }}"#
    ));
    assert_eq!(found, ["GET http://a/x", "POST http://b/y"]);
    // The guess from the name only counts where the method is not known.
    let found = calls(
        r#"void send(HttpMethod targetMethod, String url) { rest.exchange(url, targetMethod, null, X.class); }
        void go() { send(HttpMethod.POST, "http://a/x"); send(q.read(), "http://b/y"); }"#,
    );
    assert_eq!(found, ["GET http://b/y", "POST http://a/x"]);
    // `m` in the URL is no variable.
    let found = calls(
        r#"void go() { HttpMethod m = HttpMethod.PUT; if (x) { m = HttpMethod.GET; } rest.exchange("http://b/m", m, null, X.class); }"#,
    );
    assert_eq!(found, ["GET http://b/m", "PUT http://b/m"]);
    let set = r#"HttpMethod m; String u; if (x) { m = HttpMethod.GET; u = "http://a"; } else { m = HttpMethod.POST; u = "http://b"; }"#;
    let own = format!("void go() {{ {set} rest.exchange(u + \"/x\", m, null, X.class); }}");
    let passed = format!("{send} void go() {{ {set} send(m, u, \"/x\"); }}");
    for members in [own, passed] {
        assert!(calls(&members).is_empty(), "{members}");
    }
}

#[test]
fn helper_of_the_url_is_found_by_the_type_of_the_method() {
    let helpers = r#"String url(HttpMethod m) { return "http://b/x"; } String url(String m) { return "http://b/y"; }
        final HttpMethod m; Client(HttpMethod m) { this.m = m; } static void make() { new Client(HttpMethod.PUT).go(); }"#;
    for argument in [
        "HttpMethod.PUT",
        "Verbs.READ",
        "m",
        "HttpMethod.valueOf(\"PUT\")",
    ] {
        let found = calls(&format!(
            "{helpers} void go() {{ String u = url({argument}); rest.getForObject(u, X.class); }}"
        ));
        assert_eq!(found, ["GET http://b/x"], "{argument}");
    }
}

#[test]
fn unknown_method_of_a_caller_in_another_file() {
    let client = "package p; class Client { RestTemplate rest; void load(HttpMethod p) { if (p == null) p = HttpMethod.GET; rest.exchange(\"http://b/x\", p, null, X.class); } }";
    let user =
        "package p; class User { Client client; void go() { client.load(HttpMethod.POST); } }";
    let files = [("svc/Client.java", client), ("svc/User.java", user)];
    assert!(evaluated(&files).restcalls.is_empty());
}

#[test]
fn method_in_the_text_of_a_constant() {
    let found = calls(
        r#"static final String P = HttpMethod.GET + "/x"; void go() { rest.getForObject("http://b/" + P, X.class); }"#,
    );
    assert_ne!(found, ["GET http://b/HttpMethod.GET/x"]);
}

#[test]
fn text_of_a_method_as_a_routing_key() {
    let code = r#"package p; class Client { RabbitTemplate rabbit;
        String key(boolean gone) { if (gone) return "DELETE"; return "UPDATE"; }
        void go(boolean g) { String k = key(g); rabbit.convertAndSend("orders", k, event); } }"#;
    let edges = evaluated(&[("svc/Client.java", code)]).message_edges;
    let found = format!("{edges:?}");
    assert!(
        found.contains("DELETE") && found.contains("UPDATE"),
        "{found}"
    );
}
