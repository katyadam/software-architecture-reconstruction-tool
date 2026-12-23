//! URLs built in local variables from fields of unknown value: the known text stays.
use crate::pipeline::java_service_lookup::targets;

/// Target of `rest.getForObject(url, ..)` after the statements `before`.
fn target(before: &str, members: &str) -> Vec<String> {
    let client = format!(
        "package p; class Client {{ RestTemplate rest; String suffix; String base; int page; boolean flag;
        Client(String base) {{ this.base = base; }}
        Object load(Item item, String id) {{ {before} return rest.getForObject(url, X.class); }} {members} }}"
    );
    let item = r#"package p; class Item { String name; public String toString() { return "Item/" + name; }
        String url() { return "http://item/" + name; } }"#;
    targets(&[("svc/Client.java", &client), ("svc/Item.java", item)])
}

#[test]
fn unknown_field_is_a_hole() {
    for (before, expected) in [
        (
            r#"String url = "http://beta/items/" + suffix;"#,
            "http://beta/items/{suffix}",
        ),
        (r#"String url = base + "/items";"#, "{base}/items"),
        (
            r#"String path = "/items/" + suffix; String url = "http://beta" + path;"#,
            "http://beta/items/{suffix}",
        ),
        (
            r#"String url; if (flag) { url = "http://beta/items/" + suffix; } else { url = null; }"#,
            "http://beta/items/{suffix}",
        ),
        // Nothing is known.
        ("String url = suffix;", "{url}"),
    ] {
        assert_eq!(target(before, ""), [expected], "{before}");
    }
}

#[test]
fn branch_of_two_unknown_names_stays() {
    for (name, hole) in [("id", "{id}"), ("suffix", "{suffix}")] {
        let before = format!(
            r#"String path = "list"; if (flag) {{ path = base + {name}; }} String url = "http://beta/" + path;"#
        );
        let mut got = target(&before, "");
        got.sort();
        assert_eq!(
            got,
            [
                "http://beta/list".to_string(),
                format!("http://beta/{{base}}{hole}")
            ]
        );
    }
}

#[test]
fn appended_text_keeps_the_text_before_it() {
    for (value, expected) in [
        (r#""/items/" + suffix"#, "http://beta/items/{suffix}"),
        (r#""/items/" + id"#, "http://beta/items/{id}"),
        (r#""/items""#, "http://beta/items"),
    ] {
        let before = format!(r#"String url = "http://beta"; url += {value};"#);
        assert_eq!(target(&before, ""), [expected], "{value}");
    }
}

#[test]
fn own_helper_keeps_its_known_text() {
    let direct = r#"String helper() { return "http://beta/items/" + suffix; }"#;
    let local = r#"String helper() { String u = "http://beta/items/" + suffix; return u; }"#;
    for members in [direct, local] {
        for before in [
            "String url = helper();",
            "String url = this.helper();",
            r#"String url = helper() + "";"#,
        ] {
            let got = target(before, members);
            assert_eq!(got, ["http://beta/items/{suffix}"], "{before} {members}");
        }
    }
}

#[test]
fn optional_query_parameters_are_one_target() {
    let query = r#"if (flag) { url += "&s=" + suffix; }"#.repeat(9);
    let before = format!(r#"String url = "http://beta/items?p=1"; {query}"#);
    assert_eq!(target(&before, "").len(), 1);
    let query = r#"if (flag) { query += "&s=" + suffix; }"#.repeat(8);
    let before = format!(
        r#"String path = "/a"; if (flag) {{ path = "/b"; }} String query = "?p=1"; {query}
        String url = "http://beta" + path + query;"#
    );
    assert_eq!(target(&before, "").len(), 2);
    let paths = r#"String path = "/a"; if (flag) { path = "/b"; } String url = (flag ? base : suffix) + path;"#;
    assert_eq!(target(paths, "").len(), 2);
}

/// Such a method is found by its name alone; its text could belong to another type.
#[test]
fn method_of_another_object_stays_unknown() {
    let got = target(
        r#"String url = "http://beta/items/" + item.toString();"#,
        "",
    );
    assert_eq!(got.len(), 1, "{got:?}");
    let rest = got[0].strip_prefix("http://beta/items/");
    assert!(rest.is_some_and(|r| !r.contains('/')), "{got:?}");
    for before in ["String url = item.url();", "String url = url();"] {
        assert_eq!(target(before, ""), ["{url}"], "{before}");
    }
}
