//! Wrappers called through the module that they are in (#323).

use super::{default_destinations::edges, python_attributes::evaluated};

const FETCH: &str = "import requests\n\ndef fetch(url):\n    requests.get(url)\n";
const EMIT: &str = "producer = KafkaProducer()\n\ndef emit(topic):\n    producer.send(topic, 1)\n";

/// The known targets of the requests in `files`.
fn targets(files: &[(&str, &str)]) -> Vec<String> {
    let calls = evaluated(files).restcalls.into_iter();
    let mut found: Vec<_> = calls.map(|call| call.target_uri).collect();
    found.retain(|target| target.starts_with("http"));
    found.sort();
    found
}

/// The known destinations of the messages in `files`.
fn topics(files: &[(&str, &str)]) -> Vec<String> {
    let edges = edges(files).into_iter();
    let known = edges.filter(|e| e.unresolved.is_empty());
    let mut found: Vec<_> = known.map(|e| e.destination).collect();
    found.sort();
    found
}

/// `a/m.py` with `import` and a function that runs `call`.
fn caller(import: &str, call: &str) -> String {
    format!("{import}\n\ndef go():\n    {call}\n")
}

#[test]
fn import_forms() {
    for (import, module, path) in [
        ("from a import http", "http", "a/http.py"),
        ("from a import http as h", "h", "a/http.py"),
        ("from . import http", "http", "a/http.py"),
        ("from a.lib import http", "http", "a/lib/http.py"),
        ("from .lib import http", "http", "a/lib/http/__init__.py"),
        ("from common import http", "http", "common/http.py"),
        ("import a.http", "a.http", "a/http.py"),
        (
            "try:\n    from a import http\nexcept ImportError:\n    http = None",
            "http",
            "a/http.py",
        ),
    ] {
        let code = caller(import, &format!("{module}.fetch('http://b/x')"));
        let found = targets(&[("a/m.py", &code), (path, FETCH)]);
        assert_eq!(found, ["http://b/x"], "{import}");
        let code = caller(import, &format!("{module}.emit('orders')"));
        let found = topics(&[("a/m.py", &code), (path, EMIT)]);
        assert_eq!(found, ["orders"], "{import}");
    }
}

#[test]
fn places_of_the_import() {
    for (import, call) in [
        ("", "from a import http\n    http.fetch('http://b/x')"),
        (
            "",
            "try:\n        from a import http\n    except ImportError:\n        http = None\n    http.fetch('http://b/x')",
        ),
        // The function has its own import.
        ("h = T()", "import a.http as h\n    h.fetch('http://b/x')"),
        // Names of a scope inside the function.
        (
            "import a.http as h",
            "n = [h for h in range(3)]\n    s = sorted(n, key=lambda h: h.a)\n    h.fetch('http://b/x')",
        ),
        // The attribute of a class is no global name.
        (
            "from a import http\n\nclass C:\n    http = T()",
            "http.fetch('http://b/x')",
        ),
    ] {
        let code = caller(import, call);
        let files = [("a/m.py", &*code), ("a/http.py", FETCH)];
        assert_eq!(targets(&files), ["http://b/x"], "{code}");
    }
}

#[test]
fn names_that_are_not_the_module() {
    let import = "from a import http";
    for (import, call) in [
        // Another object with the name.
        (import, "http = T()\n    http.fetch('http://b/x')"),
        ("from a import http\nhttp = T()", "http.fetch('http://b/x')"),
        (
            "from a import http\n\ndef other(http):\n    http.fetch('http://b/x')",
            "pass",
        ),
        ("http = T()", "http.fetch('http://b/x')"),
        (
            "from a import http\n\nclass http:\n    pass",
            "http.fetch('http://b/x')",
        ),
        (
            "from a import http\n\ndef http():\n    pass",
            "http.fetch('http://b/x')",
        ),
        (
            "from a import http\n\ndef other(**http):\n    http.fetch('http://b/x')",
            "pass",
        ),
        // The import does not tell which module it is.
        (
            "from a import http\n\ndef other():\n    from a.lib import http",
            "http.fetch('http://b/x')",
        ),
    ] {
        let code = caller(import, call);
        let files = [
            ("a/m.py", &*code),
            ("a/http.py", FETCH),
            ("a/lib/http.py", "def fetch(url):\n    pass\n"),
        ];
        assert!(targets(&files).is_empty(), "{import} {call}");
    }
}

/// As in Python: the package comes before its submodule.
#[test]
fn package_that_defines_the_name() {
    let code = caller("from a import http", "http.fetch('http://b/x')");
    for (init, expected) in [
        ("", &["http://b/x"] as &[_]),
        ("from . import http\n", &["http://b/x"]),
        (
            "def create():\n    def http():\n        pass\n",
            &["http://b/x"],
        ),
        ("http = T()\n", &[]),
        ("class http:\n    pass\n", &[]),
        ("def http():\n    pass\n", &[]),
        ("from .other import http\n", &[]),
        ("from library import http\n", &[]),
    ] {
        let files = [
            ("a/m.py", &*code),
            ("a/__init__.py", init),
            ("a/http.py", FETCH),
            ("a/other.py", "http = T()\n"),
        ];
        assert_eq!(targets(&files), expected, "{init}");
    }
}

#[test]
fn modules_of_two_services() {
    let code = caller("from app import http", "http.fetch('http://b/x')");
    let quiet = "def fetch(url):\n    pass\n";
    let own = [
        ("one/app/m.py", &*code),
        ("one/app/http.py", FETCH),
        ("two/app/http.py", quiet),
    ];
    assert_eq!(targets(&own), ["http://b/x"]);
    let other = [
        ("one/app/m.py", &*code),
        ("one/app/http.py", quiet),
        ("two/app/http.py", FETCH),
    ];
    assert!(targets(&other).is_empty());
    // Only the other service has the module.
    assert!(targets(&[other[0], other[2]]).is_empty());
}

#[test]
fn wrapper_of_another_module() {
    let outer = "from a import http\n\ndef items(path):\n    http.fetch('http://b' + path)\n";
    let code = caller("from a import api", "api.items('/x')");
    let files = [
        ("a/m.py", &*code),
        ("a/api.py", outer),
        ("a/http.py", FETCH),
    ];
    assert_eq!(targets(&files), ["http://b/x"]);
}

#[test]
fn function_that_the_module_imports() {
    let code = caller("from a import lib", "lib.fetch('http://b/x')");
    let files = [
        ("a/m.py", &*code),
        ("a/lib/__init__.py", "from .http import fetch\n"),
        ("a/lib/http.py", FETCH),
    ];
    assert_eq!(targets(&files), ["http://b/x"]);
    let own = "from .http import fetch\n\ndef fetch(url):\n    pass\n";
    let files = [files[0], ("a/lib/__init__.py", own), files[2]];
    assert!(targets(&files).is_empty());
}

#[test]
fn function_inside_another_one() {
    let code = caller("from a import http", "http.fetch('http://b/x')");
    let nested = "import requests\n\ndef fetch(url):\n    pass\n\ndef other():\n    def fetch(url):\n        requests.get(url)\n";
    assert!(targets(&[("a/m.py", &code), ("a/http.py", nested)]).is_empty());
}

#[test]
fn object_in_the_module() {
    let class = "import requests\n\nclass H:\n    def fetch(self, url):\n        requests.get(url)\n\nclient = H()\n";
    let code = caller("from a import http", "http.client.fetch('http://b/x')");
    let files = [("a/m.py", &*code), ("a/http.py", class)];
    assert_eq!(targets(&files), ["http://b/x"]);
    // Not an object of the same name in another service.
    let files = [files[0], ("a/http.py", ""), ("c/other.py", class)];
    assert!(targets(&files).is_empty());
}

#[test]
fn methods_of_a_class() {
    for (decorator, first) in [("staticmethod", ""), ("classmethod", "cls, ")] {
        let http = format!(
            "import requests\n\nclass H:\n    @{decorator}\n    def fetch({first}url):\n        requests.get(url)\n"
        );
        let bus = format!(
            "producer = KafkaProducer()\n\nclass H:\n    @{decorator}\n    def emit({first}topic):\n        producer.send(topic, 1)\n"
        );
        for (import, class) in [
            ("from a.w import H", "H"),
            ("from a import w", "w.H"),
            ("import a.w", "a.w.H"),
        ] {
            let code = caller(import, &format!("{class}.fetch('http://b/x')"));
            let found = targets(&[("a/m.py", &code), ("a/w.py", &http)]);
            assert_eq!(found, ["http://b/x"], "{decorator} {import}");
            let code = caller(import, &format!("{class}.emit('orders')"));
            let found = topics(&[("a/m.py", &code), ("a/w.py", &bus)]);
            assert_eq!(found, ["orders"], "{decorator} {import}");
        }
    }
}
