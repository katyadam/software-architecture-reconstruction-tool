//! URLs, addresses and paths passed to functions that send the request (#307).

use super::python_attributes::evaluated;
use crate::pipeline::java_service_lookup::targets;

const FETCH: &str = "import requests\n\nBASE = 'http://b'\n\ndef fetch(url):\n    requests.get(url)\n\ndef items(base):\n    requests.get(base + '/items')\n\n";

fn python_files(files: &[(&str, &str)]) -> Vec<String> {
    let calls = evaluated(files).restcalls.into_iter();
    let mut found: Vec<_> = calls.map(|call| call.target_uri).collect();
    found.sort();
    found
}

/// The targets of `code` after two wrappers, of which the other has no caller.
fn python(code: &str) -> Vec<String> {
    let mut found = python_files(&[("s.py", &format!("{FETCH}{code}"))]);
    found.retain(|target| !["url", "{base}/items"].contains(&target.as_str()));
    found
}

#[test]
fn values_of_python_callers() {
    for (code, expected) in [
        ("fetch('http://b/items')\n", &["http://b/items"] as &[_]),
        ("fetch(url='http://b/items')\n", &["http://b/items"]),
        ("items('http://b')\n", &["http://b/items"]),
        ("items(BASE)\n", &["http://b/items"]),
        (
            "def go(v):\n    fetch(f'{BASE}/items/{v.id}')\n",
            &["http://b/items/{v.id}"],
        ),
        (
            "def go(v):\n    fetch(BASE + '/x/' + v.id)\n",
            &["http://b/x/{v.id}"],
        ),
        (
            "def go(n):\n    u = 'http://a/x'\n    if n:\n        u = 'http://b/x'\n    fetch(u)\n",
            &["http://a/x", "http://b/x"],
        ),
        (
            "def u(p):\n    return 'http://b/' + p\n\nfetch(u('items'))\n",
            &["http://b/items"],
        ),
        (
            "def outer(x):\n    fetch(x + '/items')\n\nouter('http://b')\n",
            &["http://b/items"],
        ),
        (
            "def again(url):\n    requests.get(url)\n    again(url)\n\nagain('http://b/x')\n",
            &["http://b/x"],
        ),
    ] {
        assert_eq!(python(code), expected, "{code}");
    }
}

#[test]
fn unknown_python_callers() {
    for code in [
        "def go(v):\n    items(v.url)\n",
        "def go(v):\n    items(read())\n",
        "def items(base):\n    requests.get(base + '/items')\n    items(base)\n",
        "x.items('http://b')\n",
    ] {
        let code = format!(
            "import requests\n\ndef items(base):\n    requests.get(base + '/items')\n\n{code}"
        );
        let found = python_files(&[("s.py", &code)]);
        assert!(
            found.iter().all(|t| t == "{base}/items"),
            "{code}: {found:?}"
        );
    }
    // The unknown caller keeps what the function gives alone.
    let code = format!("{FETCH}items('http://b')\ndef go(v):\n    items(v.url)\n");
    let found = python_files(&[("s.py", &code)]);
    assert_eq!(found, ["http://b/items", "url", "{base}/items"]);
    // A default counts beside the known callers.
    let code = "import requests\n\ndef items(base='http://a'):\n    requests.get(base + '/items')\n\nitems('http://b')\n";
    assert_eq!(
        python_files(&[("s.py", code)]),
        ["http://a/items", "http://b/items"]
    );
}

const CLIENT: &str = "import requests\n\nclass C:\n    def __init__(self, base):\n        self.base = base\n\n    def get(self, path):\n        requests.get(self.base + path)\n\n";

/// The object gives the address and the caller the path; only pairs of one call.
#[test]
fn objects_and_callers() {
    for (code, expected) in [
        ("c = C('http://a')\nc.get('/x')\n", &["http://a/x"] as &[_]),
        (
            "def go():\n    c = C('http://a')\n    c.get('/x')\n    d = C('http://b')\n    d.get('/y')\n",
            &["http://a/x", "http://b/y"],
        ),
        (
            "class D(C):\n    def go(self):\n        self.get('/x')\n\nD('http://a').go()\n",
            &["http://a/x"],
        ),
        (
            "class A:\n    def __init__(self):\n        self.c = C('http://a')\n\n    def go(self):\n        self.c.get('/x')\n\nA().go()\n",
            &["http://a/x"],
        ),
        (
            "class X:\n    def get(self, path):\n        pass\n\ndef go():\n    c = C('http://a')\n    c.get('/x')\n    x = X()\n    x.get('no')\n",
            &["http://a/x"],
        ),
    ] {
        assert_eq!(
            python_files(&[("s.py", &format!("{CLIENT}{code}"))]),
            expected,
            "{code}"
        );
    }
}

/// Arguments as an evaluator reads them, not their source.
#[test]
fn expressions_as_python_arguments() {
    let join = "def join(base, path):\n    url = base + path\n    requests.get(url)\n\n";
    let direct = "def join(base, path):\n    requests.get(base + path)\n\n";
    for (code, expected) in [
        (format!("{join}join('http://b', '/x')\n"), "http://b/x"),
        (
            format!("{direct}def go(v):\n    join('http://b/', v.p)\n"),
            "http://b/{path}",
        ),
        (
            "def go(n):\n    fetch(f'http://b/x/{n + 1}/y')\n".into(),
            "http://b/x/{n + 1}/y",
        ),
        (
            "def go(v):\n    fetch(v or 'http://b/x')\n".into(),
            "http://b/x",
        ),
    ] {
        assert_eq!(python(&code), [expected], "{code}");
    }
}

/// What a caller leaves open takes the fallback of the function, and names stay holes.
#[test]
fn python_arguments_that_are_not_known() {
    let or = "import requests\n\ndef f(path, url=None):\n    url = url or 'http://b'\n    requests.get(url + path)\n\n";
    for call in ["f('/x', None)", "f('/x')"] {
        let found = python_files(&[("s.py", &format!("{or}{call}\n"))]);
        assert_eq!(found, ["http://b/x"], "{call}");
    }
    let typed = "def f(base: str, path: str):\n    url = base + path\n    requests.get(url)\n\nf('http://b', '/x')\n";
    assert_eq!(python(typed), ["http://b/x"]);
    let port = "def f(host, port, end):\n    requests.get(f'http://{host}:{port}/x{end}')\n\nf('b', 80, '')\n";
    assert_eq!(python(port), ["http://b:80/x"]);
    let chained = "def make(url):\n    requests.get(url)\n    return requests\n\ndef go():\n    make('http://b/x').get('http://b/y')\n";
    assert_eq!(python(chained), ["http://b/x", "http://b/y"]);
}

/// Otherwise the path of the call is lost.
#[test]
fn paths_on_objects_that_are_not_known() {
    let go = "def go(v):\n    c = C(v.url)\n    c.get('/x')\n";
    let found = python_files(&[("s.py", &format!("{CLIENT}{go}"))]);
    assert_eq!(found, ["{self.base}/x"]);
    // Nothing tells which call runs on the first object.
    let other = "class S:\n    def __init__(self, c):\n        self.c = c\n\n    def go(self, v):\n        self.c.get(v)\n\nS(C('http://a')).go(1)\nd = C('http://b')\nd.get('/x')\n";
    let found = python_files(&[("s.py", &format!("{CLIENT}{other}"))]);
    assert!(found.contains(&"http://b/x".to_string()), "{found:?}");
    assert!(found.iter().any(|t| t.starts_with("http://a")), "{found:?}");
    let named = "class S:\n    def __init__(self):\n        self.base = 'http://a'\n\n    def go(self):\n        superset = C('http://b')\n        superset.get('/x')\n\nS().go()\n";
    let found = python_files(&[("s.py", &format!("{CLIENT}{named}"))]);
    assert_eq!(found, ["http://b/x"]);
}

/// The recursive call passes on what the other one gave.
#[test]
fn recursion_beside_a_known_caller() {
    let code = "import requests\n\ndef items(base, n=3):\n    requests.get(base + '/x')\n    items(base, n - 1)\n\nitems('http://b')\n";
    assert_eq!(python_files(&[("s.py", code)]), ["http://b/x"]);
}

#[test]
fn methods_of_base_and_derived_classes() {
    let derived = "class D(C):\n    def __init__(self):\n        super().__init__('http://a')\n\n    def go(self):\n        super().get('/x')\n\nD().go()\n";
    let found = python_files(&[("s.py", &format!("{CLIENT}{derived}"))]);
    assert_eq!(found, ["http://a/x"]);
    // An object of the subclass has another client.
    let code = "import requests\n\nclass M:\n    def load(self, url):\n        requests.get(url)\n\nclass N:\n    def load(self, url):\n        pass\n\nclass A:\n    def __init__(self):\n        self.c = M()\n\n    def go(self):\n        self.c.load('http://b/x')\n\nclass B(A):\n    def __init__(self):\n        self.c = N()\n";
    assert_eq!(python_files(&[("s.py", code)]), ["url"]);
}

/// `members` and a method with `body`, beside a wrapper for a URL and one for an address.
fn java(members: &str, body: &str) -> Vec<String> {
    let code = format!(
        "package p; class S {{ RestTemplate rest; static final String BASE = \"http://b\";
        String fetch(String url) {{ return rest.getForObject(url, String.class); }}
        String items(String base) {{ return rest.getForObject(base + \"/items\", String.class); }}
        {members}
        void go(Dto v) {{ {body} }} }}"
    );
    let mut found = targets(&[("S.java", &code)]);
    found.retain(|target| !["{url}", "{base}/items"].contains(&target.as_str()));
    found.sort();
    found
}

#[test]
fn values_of_java_callers() {
    for (members, body, expected) in [
        (
            "",
            r#"fetch("http://b/items");"#,
            &["http://b/items"] as &[_],
        ),
        ("", r#"items("http://b");"#, &["http://b/items"]),
        ("", "items(BASE);", &["http://b/items"]),
        (
            "",
            r#"items("http://a"); items("http://b");"#,
            &["http://a/items", "http://b/items"],
        ),
        (
            "void outer(String x) { items(x); }",
            "outer(BASE);",
            &["http://b/items"],
        ),
        (
            "String fetch(String url, int n) { return null; }",
            r#"fetch("http://a/x", 1);"#,
            &[],
        ),
        ("", "items(v.getUrl());", &[]),
    ] {
        assert_eq!(java(members, body), expected, "{members} {body}");
    }
}

/// The parameter of a function around the one that sends hides the constant of the module.
#[test]
fn values_passed_to_the_function_around() {
    let head = "import requests\n\nBASE = 'http://a'\n\n";
    let get = "requests.get(BASE + '/items')";
    let outer = format!("def outer(BASE):\n    def inner():\n        {get}\n    inner()\n\n");
    let deco = format!(
        "def outer(BASE):\n    def deco(f):\n        def wrap():\n            {get}\n        return wrap\n    return deco\n\n"
    );
    for (code, expected) in [
        (
            format!("{outer}outer('http://b')\n"),
            &["http://b/items"] as &[_],
        ),
        (
            format!("{outer}outer('http://b')\nouter('http://c')\n"),
            &["http://b/items", "http://c/items"],
        ),
        (outer.clone(), &["{BASE}/items"]),
        // No URL with a part of each.
        (
            "def outer(b):\n    def inner(p):\n        requests.get(b + p)\n    inner('/items')\n\nouter('http://b')\n".to_string(),
            &["{b}/items"],
        ),
        (
            format!("{deco}@outer('http://b')\ndef go():\n    pass\n"),
            &["http://b/items"],
        ),
        (
            format!(
                "def outer(h):\n    BASE = f'http://{{h}}:80'\n    def inner():\n        {get}\n\nouter('b')\n"
            ),
            &["http://b:80/items"],
        ),
        (
            format!(
                "def outer():\n    BASE = 'http://b'\n    def set():\n        nonlocal BASE\n        BASE = 'http://c'\n    set()\n    {get}\n"
            ),
            &["http://b/items", "http://c/items"],
        ),
    ] {
        assert_eq!(
            python_files(&[("s.py", &format!("{head}{code}"))]),
            expected,
            "{code}"
        );
    }
}
