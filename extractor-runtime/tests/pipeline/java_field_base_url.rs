//! Base URLs held in Java fields: the declaration decides, not the spelling of the name.
use crate::pipeline::java_service_lookup::targets;

const KNOWN: &str = "http://beta/items";

/// Target of the only REST call; `fields` stands in the calling class, `other` is its own file.
fn target(class: &str, fields: &str, url: &str, members: &str, other: &str) -> String {
    target_in(
        class,
        &format!(
            "{fields} Object load(int n) {{ return rest.getForObject({url}, X.class); }} {members}"
        ),
        other,
    )
}

fn target_in(class: &str, body: &str, other: &str) -> String {
    let code = format!("package p;\n{class} {{ RestTemplate rest; {body} }}\n");
    let mut got = targets(&[
        ("svc/Client.java", code.as_str()),
        ("svc/Other.java", other),
    ]);
    assert_eq!(got.len(), 1, "{body}: {got:?}");
    got.remove(0)
}

const BASE: &str = r#"private String base = "http://beta";"#;
const URL: &str = r#"base + "/items""#;

#[test]
fn declared_value_is_the_base() {
    for (fields, url) in [
        (BASE, URL),
        (BASE, r#"this.base + "/items""#),
        (BASE, r#"String.format("%s/items", base)"#),
        (r#"private static final String base = "http://beta";"#, URL),
        (r#"final String base = "http://" + "beta";"#, URL),
        (
            r#"static final String HOST = "beta"; private String base = "http://" + HOST;"#,
            URL,
        ),
        (r#"@Deprecated String base = "http://beta";"#, URL),
        (
            r#"protected String BASE = "http://beta";"#,
            r#"BASE + "/items""#,
        ),
    ] {
        let got = target("@Service class Client", fields, url, "", "");
        assert_eq!(got, KNOWN, "{fields} {url}");
    }
    let urls = r#"package p; class Urls { static String base = "http://beta"; }"#;
    let got = target("class Client", "", r#"Urls.base + "/items""#, "", urls);
    assert_eq!(got, KNOWN);
}

#[test]
fn assigned_field_stays_unknown() {
    for members in [
        "Client(String base) { this.base = base; }",
        "Client(String s) { base = s; }",
        "void setBase(String base) { this.base = base; }",
        "void add(String s) { base += s; }",
        "class Inner { void set(String s) { base = s; } }",
        "void copy(Client c) { c.base = null; }",
        "void later(String s) { Runnable r = () -> { base = s; }; }",
    ] {
        let got = target("class Client", BASE, URL, members, "");
        assert_eq!(got, "{base}/items", "{members}");
    }
    let open = r#"String base = "http://beta";"#;
    for other in [
        "package p; class Other { void f(Client c) { c.base = null; } }",
        "package p; class Other extends Client { Other(String s) { base = s; } }",
        "package p; class Other extends Client { Other(String s) { this.base = s; } }",
    ] {
        assert_eq!(target("class Client", open, URL, "", other), "{base}/items");
        // Another file can't assign this one.
        assert_eq!(target("class Client", BASE, URL, "", other), KNOWN);
    }
}

#[test]
fn assignments_of_other_variables_do_not_count() {
    let open = r#"String base = "http://beta";"#;
    for other in [
        "package p; class Other { String base; Other(String s) { this.base = s; } }",
        "package p; class Other { void f(String base) { base = null; } }",
    ] {
        assert_eq!(target("class Client", open, URL, "", other), KNOWN);
    }
    let beside = "static class Other { String base; Other(String base) { this.base = base; } }";
    assert_eq!(target("class Client", BASE, URL, beside, ""), KNOWN);
}

#[test]
fn annotations_that_set_a_field_leave_it_unknown() {
    let field = |annotation: &str| format!("{annotation} {BASE}");
    for annotation in [
        r#"@Value("${b.url}")"#,
        "@Autowired",
        "@NacosValue",
        "@Setter",
    ] {
        let got = target("class Client", &field(annotation), URL, "", "");
        assert_eq!(got, "{base}/items", "{annotation}");
    }
    for annotation in [
        "@Data",
        "@Setter",
        "@AllArgsConstructor",
        "@Builder",
        r#"@ConfigurationProperties(prefix = "b")"#,
    ] {
        let class = format!("{annotation} class Client");
        assert_eq!(target(&class, BASE, URL, "", ""), "{base}/items", "{class}");
        for fixed in ["final", "static"] {
            let fields = BASE.replace("private", fixed);
            assert_eq!(target(&class, &fields, URL, "", ""), KNOWN, "{class}");
        }
    }
}

/// No case may give the value of the field `base` of `Client`.
#[test]
fn another_variable_of_the_name_hides_the_field() {
    let get = format!("rest.getForObject({URL}, X.class);");
    for method in [
        "void f(String base) { GET }",
        "void f() { String base = pick(); GET }",
        "void f() { for (String base : all) { GET } }",
        "void f() { while (true) { String base = pick(); GET } }",
        "void f() { all.forEach(base -> { GET }); }",
        "void f() { all.forEach((base, n) -> { GET }); }",
        "void f() { all.forEach((String base) -> { GET }); }",
        "void f(Object o) { if (o instanceof String base) { GET } }",
        "void f() { try { g(); } catch (Failure base) { GET } }",
        "void f(String base) { new Thread() { public void run() { GET } }; }",
        "void f() { new Thread() { String base = pick(); public void run() { GET } }; }",
        "Runnable r = new Runnable() { String base = pick(); public void run() { GET } };",
        "static class Inner { RestTemplate rest; String base; void f() { GET } }",
        "record Inner(String base, RestTemplate rest) { void f() { GET } }",
    ] {
        let body = format!("{BASE} {}", method.replace("GET", &get));
        let got = target_in("class Client", &body, "");
        assert!(!got.contains("beta"), "{method}: {got}");
    }
}

#[test]
fn inherited_field_hides_the_one_of_the_outer_class() {
    let inner = |url: &str| {
        format!(
            "{BASE} static class Inner extends Middle {{ RestTemplate rest; \
             void f() {{ rest.getForObject({url}, X.class); }} }}"
        )
    };
    let parents =
        |field: &str| format!("package p; class Middle extends Top {{}} class Top {{ {field} }}");
    let hidden = parents("protected String base;");
    let got = target_in("class Client", &inner(URL), &hidden);
    assert_eq!(got, "{base}/items");
    let got = target_in("class Client", &inner(URL), &parents(""));
    assert_eq!(got, KNOWN);
    // The superclass can be outside the project.
    let own = r#"this.base + "/items""#;
    let got = target_in("class Client", &inner(own), "");
    assert_eq!(got, "{this.base}/items");
}

#[test]
fn field_inherited_by_an_anonymous_class_hides_the_one_around_it() {
    let get = |url: &str| format!("rest.getForObject({url}, X.class);");
    let job =
        |field: &str| format!("package p; class Job<T> extends Top {{}} class Top {{ {field} }}");
    let places = [
        "Job make() { return new Job() { void go() { GET } }; }",
        "Job made = new p.Job<String>() { void go() { GET } };",
        "Job make() { return new Job() { Object o = new Object() { void go() { GET } }; }; }",
        "Job make() { return new Job() { Runnable r() { return () -> { GET }; } }; }",
        "Object make() { return new Object() { Job j = new Job() { void go() { GET } }; }; }",
    ];
    for place in places {
        let body = format!("{BASE} {}", place.replace("GET", &get(URL)));
        for field in [
            r#"String base = "http://job";"#,
            "protected String base;",
            r#"static final String base = "http://job";"#,
        ] {
            let got = target_in("class Client", &body, &job(field));
            assert_eq!(got, "{base}/items", "{place} {field}");
        }
        for field in [
            "",
            r#"private String base = "http://job";"#,
            "private String base;",
        ] {
            let got = target_in("class Client", &body, &job(field));
            assert_eq!(got, KNOWN, "{place} {field}");
        }
        let own = format!(
            "{BASE} {}",
            place.replace("GET", &get(r#"this.base + "/items""#))
        );
        let got = target_in("class Client", &own, "");
        assert_eq!(got, "{this.base}/items", "{place}");
    }
}

#[test]
fn supertype_is_the_one_the_class_sees() {
    let get = format!("rest.getForObject({URL}, X.class);");
    let inner =
        format!("static class Inner extends Middle {{ RestTemplate rest; void f() {{ {get} }} }}");
    let in_job = |fields: &str, url: &str| {
        format!(
            "Object f() {{ return new Middle() {{ class Inner {{ {fields} \
             void go() {{ RestTemplate rest = pick(); rest.getForObject({url}, X.class); }} }} }}; }}"
        )
    };
    let unknown = "{base}/items";
    let middle = "package p; class Middle { protected String base; }";
    let member = "package p; class Base { static class Middle { protected String base; } }";
    let outer = r#"String base = "http://outer";"#;
    let same = r#"this.base + "/items""#;
    for (class, body, other, expected) in [
        ("class Client", format!("{BASE} {inner}"), middle, unknown),
        (
            "class Client extends Base",
            format!("{BASE} {inner}"),
            member,
            unknown,
        ),
        (
            "class Client",
            format!("{BASE} static class Other {{ static class Middle {{}} }} {inner}"),
            middle,
            unknown,
        ),
        // The own field of a class comes before those of the classes around it.
        (
            "class Client",
            format!("{outer} {}", in_job(BASE, URL)),
            middle,
            KNOWN,
        ),
        (
            "class Client",
            format!("{outer} {}", in_job(BASE, same)),
            middle,
            KNOWN,
        ),
        (
            "class Client",
            format!("{outer} {}", in_job("", URL)),
            middle,
            unknown,
        ),
        (
            "class Client",
            format!(
                "{BASE} void a() {{ class Job {{ private String base; }} }} void z() {{ \
                 class Job {{ protected String base; }} \
                 class In extends Job {{ void go() {{ RestTemplate rest = pick(); {get} }} }} }}"
            ),
            "",
            unknown,
        ),
    ] {
        assert_eq!(target_in(class, &body, other), expected, "{class} {body}");
    }
    for (visibility, expected) in [("", KNOWN), ("protected", unknown)] {
        let job = format!("package lib; public class Job {{ {visibility} String base; }}");
        let code = format!(
            "package p; import lib.Job; class Client {{ RestTemplate rest; {BASE} \
             Job f() {{ return new Job() {{ void go() {{ {get} }} }}; }} }}"
        );
        let got = targets(&[("a/p/Client.java", &code), ("a/lib/Job.java", &job)]);
        assert_eq!(got, [expected], "{visibility}");
    }
}

/// A subclass inside its own superclass, and a class of another service with the same name.
#[test]
fn inheriting_the_field_itself_does_not_hide_it() {
    let get = "rest.getForObject(BASE + \"/items\", X.class);";
    for place in [
        "Client make() { return new Client() { void go() { GET } }; }",
        "static class Inner extends Client { static RestTemplate rest; void go() { GET } }",
    ] {
        let body = format!(
            r#"static final String BASE = "http://beta"; {}"#,
            place.replace("GET", get)
        );
        let copy = r#"package p; class Client { static final String BASE = "http://copy"; }"#;
        let code = format!("package p;\nclass Client {{ static RestTemplate rest; {body} }}\n");
        let files = [
            ("a/src/Client.java", code.as_str()),
            ("b/src/Client.java", copy),
        ];
        assert_eq!(targets(&files), [KNOWN], "{place}");
    }
}

/// The body of an enum constant inherits from the enum: its own field, else that of its interface.
#[test]
fn enum_constant_body_sees_the_field_of_the_enum() {
    let marker = r#"package p; interface Marker { String base = "http://marker"; }"#;
    let code = |field: &str| {
        format!(
            r#"package p; class Client {{ {BASE} enum Kind implements Marker {{ ONE {{ void go() {{ rest.getForObject(base + "/items", X.class); }} }};
            static RestTemplate rest; {field} void go() {{}} }} }}"#
        )
    };
    for (field, expected) in [
        (
            r#"static String base = "http://enum";"#,
            "http://enum/items",
        ),
        ("", "http://marker/items"),
    ] {
        let code = code(field);
        let got = targets(&[("svc/Client.java", &code), ("svc/Marker.java", marker)]);
        assert_eq!(got, [expected], "{field}");
    }
}

#[test]
fn anonymous_subclass_assigns_the_field_of_its_superclass() {
    let other =
        "package p; class Other { String base; Client c = new Client() {{ base = pick(); }}; }";
    let open = r#"String base = "http://beta";"#;
    assert_eq!(target("class Client", open, URL, "", other), "{base}/items");
}

#[test]
fn field_of_another_class_is_not_taken() {
    let other = r#"package p; class Other { String base = "http://beta"; }"#;
    let got = target("class Client", "private String base;", URL, "", other);
    assert_eq!(got, "{base}/items");
    // Two nested types of one name.
    let body = r#"static class A { static class In { String base = "http://a"; } }
        static class B { static class In { RestTemplate rest; String base = "http://beta"; void f() { rest.getForObject(base + "/items", X.class); } } }"#;
    assert_eq!(target_in("class Client", body, ""), "{base}/items");
}
