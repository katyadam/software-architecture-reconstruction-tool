//! `""` from a helper is an optional part of a URL behind a path, and no host (#277).

use crate::pipeline::call_site_values::{java, python};

/// Targets of `url`, where `find` returns `first` or else `last`, in Java and Python.
fn targets(url: &str, first: &str, last: &str) -> [Vec<String>; 2] {
    let members = format!(
        "String url = {url}; GET; }} String find(int n) {{ if (n > 0) {{ return {first:?}; }} return {last:?};"
    );
    let nested = format!(
        "    def find(n):\n        if n:\n            return {first:?}\n        return {last:?}\n    url = {url}\n    GET\n"
    );
    [java(&members), python(&nested)].map(|mut targets| {
        targets.sort();
        targets
    })
}

#[test]
fn an_empty_path_is_a_value() {
    let expected = ["http://beta/items", "http://beta/items/detail"];
    for (first, last) in [("", "/detail"), ("/detail", "")] {
        let got = targets(r#""http://beta/items" + find(n)"#, first, last);
        assert_eq!(got, [expected, expected], "{first:?} {last:?}");
    }
}

#[test]
fn an_empty_host_name_is_no_value() {
    for host in ["beta", "beta/api", "beta:80/api"] {
        let got = targets(r#""http://" + find(n) + "/items""#, "", host);
        let expected = [format!("http://{host}/items")];
        assert_eq!(got, [expected.clone(), expected]);
    }
}
