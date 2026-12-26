//! Python values that chained and augmented assignments, `:=` and the targets of `with` give
//! (#263, #264).

use super::{
    call_site_values::targets,
    python_attributes::{UNKNOWN, evaluated, found},
};

const A: &str = "http://a/i";
const B: &str = "http://b/i";
/// The target if the variable has no known value.
const HOLE: &str = "url";

/// Checks the targets of `requests.get(url)`, written `GET`, in functions with these bodies, in
/// methods and in nested functions, and the topics of the same code. `A` and `B` are URLs.
fn check(cases: &[(&str, &[&str])]) {
    for (body, expected) in cases {
        let body = body
            .replace("\"A\"", &format!("\"{A}\""))
            .replace("\"B\"", &format!("\"{B}\""));
        let code = |call: &str| {
            let body = body.replace("GET", call);
            let deep = body.replace("\n ", "\n  ");
            [
                format!("def load(n, xs):\n{body}"),
                format!("class C:\n def load(self, n, xs):\n {deep}"),
                format!("def outer():\n def load(n, xs):\n {deep}\n load()\n"),
            ]
        };
        for code in code("requests.get(url)") {
            let code = format!("import requests\n\n{code}");
            assert_eq!(sorted(targets("svc/a.py", &code)), *expected, "{code}");
        }
        for code in code("producer.send(url, n)") {
            assert_eq!(topics_of(&code), *expected, "{code}");
        }
    }
}

fn topics_of(code: &str) -> Vec<String> {
    let made = "from kafka import KafkaProducer\n\nproducer = KafkaProducer()\n\n";
    let edges = evaluated(&[("svc/a.py", &format!("{made}{code}"))]).message_edges;
    sorted(
        edges
            .into_iter()
            .map(|edge| edge.destination.replace(['{', '}'], ""))
            .collect(),
    )
}

fn sorted(mut found: Vec<String>) -> Vec<String> {
    found.sort();
    found.dedup();
    found
}

#[test]
fn every_target_of_a_chain_gets_the_value() {
    check(&[
        (" a = url = \"A\"\n GET\n", &[A]),
        (" url = a = \"A\"\n GET\n", &[A]),
        (" a = url = b = \"A\"\n GET\n", &[A]),
        (" url = \"B\"\n a = url = \"A\"\n GET\n", &[A]),
        (" xs[0] = url = \"A\"\n GET\n", &[A]),
        (
            " n.a, b = c = \"B\", \"A\"\n url = c[1]\n url = \"A\"\n GET\n",
            &[A],
        ),
        (" url = \"http://a\"\n url = a = url + \"/i\"\n GET\n", &[A]),
        (" url = \"http://a\"\n a = url = url + \"/i\"\n GET\n", &[A]),
        (" url = \"A\"\n a = b = MISSING\n GET\n", &[A]),
        (
            " a, b = \"B\", \"A\"\n a, b = c = b, a\n url = a\n GET\n",
            &[A],
        ),
        (" url = \"B\"\n if n:\n  a = url = \"A\"\n GET\n", &[A, B]),
    ]);
}

#[test]
fn an_augmented_assignment_extends_the_value() {
    check(&[
        (" url = \"http://a\"\n url += \"/i\"\n GET\n", &[A]),
        (" url = \"http://%s/i\"\n url %= \"a\"\n GET\n", &[A]),
        (" p = \"/i\"\n url = \"http://a\"\n url += p\n GET\n", &[A]),
        (" url = \"A\"\n a = 0\n a += MISSING\n GET\n", &[A]),
        (
            " url = \"A\"\n if n:\n  url += \"/x\"\n GET\n",
            &[A, "http://a/i/x"],
        ),
        (
            " if n:\n  url = \"http://a\"\n else:\n  url = \"http://b\"\n url += \"/i\"\n GET\n",
            &[A, B],
        ),
        (
            " for x in xs:\n  url = \"http://a\"\n  url += \"/i\"\n  GET\n",
            &[A],
        ),
    ]);
}

/// Only for URLs: a topic is known as a whole or not at all.
#[test]
fn parts_that_are_not_known_are_holes() {
    for (body, expected) in [
        (
            "url = 'http://a/i'\n url += n\n GET",
            &["http://a/i{n}"] as &[_],
        ),
        (
            "url = 'http://a/i'\n url += '?a=' + n\n GET",
            &["http://a/i?a={n}"],
        ),
        (
            "url = 'http://a/i'\n url += read(n)\n GET",
            &["http://a/i{unknown()}"],
        ),
        (
            "url = 'http://a/i'\n for x in xs:\n  url += '/' + x\n GET",
            &["http://a/i", "http://a/i/{x}"],
        ),
        (
            "p = 80\n p += 1\n p += n\n url = f'http://a/{p}'\n GET",
            &["http://a/{p}"],
        ),
        ("url = 'http://%(h)s/i'\n url %= {'h': 'a'}\n GET", &[A]),
        ("url = 'http://a/%d'\n url %= 5\n GET", &["http://a/5"]),
        ("n += 'x'\n url = f'http://a/{n}'\n GET", &["http://a/{n}"]),
        (
            "url = 'http://a'\n while (url := url + '/i'):\n  GET\n  break",
            &[A],
        ),
        (
            "url = make(n)\n GET\n\ndef make(p):\n u = 'http://a'\n u += '/' + p\n return u",
            &["http://a/{n}"],
        ),
        ("a = (url, b) = 'http://a/i', 1\n GET", &[A]),
        (
            "while (url := 'http://a/i') and n:\n  url = 1\n  break\n else:\n  GET",
            &[A],
        ),
    ] {
        let body = body.replace("GET", "requests.get(url)");
        let code = format!("import requests\n\ndef load(n, xs):\n {body}\n");
        assert_eq!(sorted(targets("svc/a.py", &code)), expected, "{code}");
    }
}

#[test]
fn a_walrus_binds_before_the_code_after_it() {
    check(&[
        (" url = \"B\"\n if (url := \"A\"):\n  GET\n", &[A]),
        (" url = \"B\"\n if (url := \"A\"):\n  pass\n GET\n", &[A]),
        (
            " url = \"B\"\n if n and (url := \"A\") != n:\n  GET\n",
            &[A],
        ),
        (
            " url = \"B\"\n if n and (url := \"A\") and GET:\n  pass\n",
            &[A],
        ),
        (
            " url = \"B\"\n if n and (url := \"A\"):\n  pass\n GET\n",
            &[A, B],
        ),
        (" url = \"B\"\n if n or (url := \"A\"):\n  GET\n", &[A, B]),
        (
            " url = \"B\"\n if n or (url := \"A\"):\n  pass\n else:\n  GET\n",
            &[A],
        ),
        (
            " url = \"B\"\n if n:\n  pass\n elif (url := \"A\"):\n  GET\n",
            &[A],
        ),
        (
            " url = \"B\"\n if n:\n  pass\n elif (url := \"A\"):\n  pass\n GET\n",
            &[A, B],
        ),
        (" url = \"B\"\n while (url := \"A\"):\n  GET\n", &[A]),
        (" url = \"B\"\n while n and (url := \"A\"):\n  GET\n", &[A]),
        (
            " url = \"B\"\n if (url := \"A\") and n:\n  pass\n elif GET:\n  pass\n",
            &[A],
        ),
        (" url = \"B\"\n n(url := \"A\")\n GET\n", &[A]),
        (" url = \"B\"\n a = (url := \"A\")\n GET\n", &[A]),
        (
            " url = \"B\"\n a = (url := \"A\") if n else 1\n GET\n",
            &[A, B],
        ),
        (
            " url = \"B\"\n a = [url := \"A\" for x in xs]\n GET\n",
            &[A, B],
        ),
        (
            " url = \"B\"\n a = [GET for x in xs if (url := \"A\")]\n",
            &[A],
        ),
        (" url = \"A\"\n a = lambda: (url := \"B\")\n GET\n", &[A]),
        (" url = \"A\"\n if (a := MISSING):\n  GET\n", &[A]),
    ]);
}

#[test]
fn a_new_value_that_is_not_known_replaces_the_old_one() {
    check(&[
        (" url = \"B\"\n a = url = n()\n GET\n", &[HOLE]),
        (" url = \"B\"\n url |= n\n GET\n", &[HOLE]),
        (" url = \"B\"\n while (url := n()):\n  GET\n", &[HOLE]),
        (
            " url = \"B\"\n while (url := n()):\n  pass\n GET\n",
            &[HOLE],
        ),
        (" url = \"B\"\n with n() as (url, a):\n  GET\n", &[HOLE]),
        (
            " url = \"B\"\n with n() as a, n() as [b, (c, *url)]:\n  pass\n GET\n",
            &[HOLE],
        ),
        (" url = \"A\"\n with n() as xs[url]:\n  GET\n", &[A]),
    ]);
}

#[test]
fn attributes() {
    let class =
        |init: &str| format!("class C:\n    def __init__(self, n):\n        {init}\n\n<USE>");
    let conf = "class Conf:\n    def __init__(self, base):\n        self.base = base\n\n";
    for init in [
        "self.a = self.base = 'a'",
        "self.base = self.a = 'a'",
        "a = self.base = 'a'",
        "self.base = ''\n        self.base += 'a'",
        "a = 'a'\n        self.a = self.base = a",
        "a = conf = Conf('a')\n        self.base = conf.base",
    ] {
        let [urls, topics] = found(&format!("{conf}{}", class(init)), &[]);
        assert_eq!(urls, ["a/items"], "{init}");
        assert_eq!(topics, ["a"], "{init}");
    }
    for init in [
        "self.base = 'b'\n        self.base |= n",
        "self.base = 1\n        self.base += 1",
        "self.base = 'b'\n        with n() as (self.base, a):\n            pass",
    ] {
        assert_eq!(found(&class(init), &[])[0], [UNKNOWN], "{init}");
    }
}

#[test]
fn variables_of_the_module() {
    for module in [
        "URL = X = \"A\"",
        "X = URL = \"A\"",
        "URL = \"http://\"\nURL += \"a/i\"",
        "P = \"a/i\"\nURL = \"http://\"\nURL += P",
        "URL = \"B\"\nif (URL := \"A\"):\n    pass",
    ] {
        let module = module.replace("\"A\"", "\"http://a/i\"");
        let code = format!("import requests\n\n{module}\n\ndef load():\n    requests.get(URL)\n");
        assert_eq!(targets("svc/a.py", &code), [A], "{code}");
        let code = format!("{module}\n\ndef load(v):\n    producer.send(URL, v)\n");
        assert_eq!(topics_of(&code), [A], "{code}");
    }
}

#[test]
fn variables_of_a_class() {
    for (body, expected) in [
        ("a = base = 'a'", "a/items"),
        ("base = a = 'a'", "a/items"),
        ("b = 'a'\n    b = base = b + 'x'", UNKNOWN),
    ] {
        let [urls, _] = found(&format!("class C:\n    {body}\n\n<USE>"), &[]);
        assert_eq!(urls, [expected], "{body}");
    }
}
