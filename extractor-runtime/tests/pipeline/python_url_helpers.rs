//! Python helpers called on `self`, and helpers as a part of a URL (#283, #284).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use python_extractor::extraction::parse::extract_syntactic;

const URL: &str = "http://beta/items";
const ID: &str = "http://beta/items/{item}";

pub(super) fn targets(files: &[(&str, &str)]) -> Vec<String> {
    let records = files
        .iter()
        .map(|(path, code)| extract_syntactic(code, path).expect("extraction should succeed"));
    let ir = build_project_ir(records.collect());
    let consts = PerFileModuleConsts::default();
    let calls = evaluate(&ir, &HashMap::new(), &HashMap::new(), &consts).restcalls;
    calls.into_iter().map(|call| call.target_uri).collect()
}

/// Targets of a call of `url` in a method of a class with `methods`, inline and by a variable.
fn in_class(
    url: &str,
    bases: &str,
    methods: &str,
    before: &str,
    others: &[(&str, &str)],
) -> [Vec<String>; 2] {
    let load = |body: &str| {
        let code = format!(
            "import requests\n{before}\n\nclass C{bases}:\n{methods}\n    async def load(self, n, item):\n        {body}\n"
        );
        let mut files = vec![("svc/client.py", code.as_str())];
        files.extend(others);
        targets(&files)
    };
    [
        load(&format!("requests.get({url})")),
        load(&format!("url = {url}\n        requests.get(url)")),
    ]
}

const BASE: &str = "    def base(self):\n        return 'http://beta'\n";
const FIND: &str = "    def find(self, n):\n        return 'http://beta/items'\n";
const JOIN: &str =
    "    def join(self, path='/items', *, v=1):\n        return 'http://beta' + path\n";
const FILL: &str = "    async def fill(self, path):\n        return f'{self.base()}{path}'\n";

#[test]
fn methods_of_the_own_object() {
    let methods = [BASE, FIND, JOIN, FILL].concat();
    for (url, expected) in [
        ("self.find(n)", URL),
        ("self.base() + '/items'", URL),
        ("f'{self.base()}/items'", URL),
        ("self.base() + '/items/' + item", ID),
        ("f'{self.base()}/items/{item}'", ID),
        ("self.join()", URL),
        ("self.join('/items', v=2)", URL),
        ("self.join(path='/items')", URL),
        ("self.join('/items/' + item)", ID),
        ("await self.fill('/items/' + item)", ID),
        ("f\"{await self.fill('/items')}\"", URL),
    ] {
        let got = in_class(url, "", &methods, "", &[]);
        assert_eq!(got, [[expected], [expected]], "{url}");
    }
}

#[test]
fn the_class_of_the_object_counts() {
    let other = "class B:\n    def find(self, n):\n        return 'http://decoy/items'\n";
    let base = "class A:\n    def find(self, n):\n        return 'http://beta/items'\n";
    let inherited = format!("{base}\nclass B(A):\n    pass\n");
    let files = [("svc/base.py", base)];
    let imported = "from base import A as B";
    for (bases, methods, before, others) in [
        ("", FIND, other, &[] as &[_]),
        ("(B)", FIND, other, &[]),
        ("(B)", "", inherited.as_str(), &[]),
        ("(B)", "", imported, &files),
    ] {
        let got = in_class("self.find(n)", bases, methods, before, others);
        assert_eq!(got, [[URL], [URL]], "{bases} {before}");
        if !bases.is_empty() && methods.is_empty() {
            let got = in_class("super().find(n)", bases, methods, before, others);
            assert_eq!(got, [[URL], [URL]], "super {before}");
        }
    }
}

/// A wrong URL is worse than none.
#[test]
fn unsure_methods_give_no_url() {
    let decoy =
        "class D:\n    @staticmethod\n    def find(n):\n        return 'http://decoy/items'\n";
    let decoy = &format!("{decoy}\nclass E:\n{FIND}");
    let twice = [FIND, FIND.replace("beta", "decoy").as_str()].concat();
    for (url, bases, methods) in [
        ("self.find(n)", "(library.B)", ""),
        ("self.find(n)", "", ""),
        ("self.find(n)", "", twice.as_str()),
        ("self.find(*n)", "", FIND),
        ("self.find(n, 1)", "", FIND),
        ("self.find(other=n)", "", FIND),
        ("self.join(*n)", "", JOIN),
        ("C.join(self)", "", JOIN),
        ("self.find(n)", "(E)", "    find, other = make()\n"),
        ("self.find(n)", "(E)", "    other = find = make()\n"),
        ("self.find(n)", "(E)", "    find = lambda self, n: n\n"),
        (
            "self.find(n)",
            "(E)",
            "    if DEV:\n        def find(self, n):\n            return n\n",
        ),
        ("self.find(n) + '/x'", "(library.B)", ""),
    ] {
        for uris in in_class(url, bases, methods, decoy, &[]) {
            assert!(
                uris.iter().all(|uri| !uri.contains("http")),
                "{url} {uris:?}"
            );
        }
    }
}

#[test]
fn unknown_parts_are_holes() {
    let methods = "    def attribute(self):\n        return self.url + '/items'\n
    def host(self):\n        host = self.lookup()\n        return f'http://{host}/items'\n";
    let got = in_class("self.attribute()", "", methods, "", &[]);
    assert_eq!(got, [["{self.url}/items"], ["{self.url}/items"]]);
    let got = in_class("f'{self.attribute()}/x'", "", methods, "", &[]);
    assert_eq!(got, [["{self.attribute()}/x"], ["{self.attribute()}/x"]]);
    // Not the variable `host` of the caller.
    let got = in_class("self.host()", "", methods, "host = 'decoy'", &[]);
    assert_eq!(
        got,
        [
            ["http://{host().host}/items"],
            ["http://{host().host}/items"]
        ]
    );
}

/// Each method has two calls of the next one: 2^40 paths.
#[test]
fn many_paths_end() {
    let next = |i| {
        format!(
            "    def m{i}(self):\n        a = self.m{0}()\n        return a + self.m{0}()\n",
            i + 1
        )
    };
    let methods: String = (0..40).map(next).collect();
    let got = in_class("self.m0()", "", &(methods + FIND), "", &[]);
    assert_eq!(got, [["self.m0()"], ["url"]]);
}

/// Names of the caller and of the helper, or of their files, can be equal.
#[test]
fn equal_names_keep_their_values() {
    let methods = "    def url(self, path, item='eu', v=1):\n        if self.x:\n            item = item\n        return f'http://beta/v{v}/{item}' + path\n";
    let got = in_class("self.url('/r/' + item)", "", methods, "", &[]);
    let expected = "http://beta/v1/eu/r/{item}";
    assert_eq!(got, [[expected], [expected]]);
    let base = |v| {
        format!(
            "V = '{v}'\n\nclass A:\n    def url(self):\n        return 'http://beta/' + V + '/items'\n"
        )
    };
    for (v, expected) in [
        ("v2", "http://beta/v2/items"),
        ("v1", "http://beta/v1/items"),
    ] {
        let base = base(v);
        let files = [("svc/base.py", base.as_str())];
        let got = in_class(
            "self.url()",
            "(A)",
            "",
            "from base import A\nV = 'v2'\n",
            &files,
        );
        assert_eq!(got, [[expected], [expected]]);
    }
}

#[test]
fn names_of_the_module_of_the_helper() {
    let constants = "V = 'v2'\nHOST = 'http://beta'\n";
    let methods = "    def url(self):\n        return f'{HOST}/{V}'\n\n    def sum(self, path):\n        return HOST + path\n
    def of(self, service):\n        return f'http://beta/{service.value}/x'\n\n    def named(self):\n        value = self.n\n        return f'http://beta/{value}/x'\n
    def key(self, name):\n        return f'{self.prefix}:{name}'\n\n    def parts(self):\n        return 'a'\n";
    for (url, expected) in [
        ("self.url()", "http://beta/v2"),
        ("self.sum('/items')", URL),
        ("self.of(n)", "http://beta/{n}/x"),
        ("self.named()", "http://beta/{named()}/x"),
        (
            "self.base() + '/items/' + n['id'] + '/x'",
            "http://beta/items/{unknown()}/x",
        ),
        (
            "f\"http://beta/{'-'.join(self.parts())}\"",
            "http://beta/{'-'.join(self.parts())}",
        ),
    ] {
        let methods = [methods, BASE].concat();
        let got = in_class(url, "", &methods, constants, &[]);
        assert_eq!(got, [[expected], [expected]], "{url}");
    }
    let [inline, _] = in_class("self.key(\"user\")", "", methods, "", &[]);
    assert!(inline.is_empty(), "{inline:?}");
    // An object in the module, not the module.
    let urls = [(
        "svc/urls.py",
        "def find(n):\n    return 'http://decoy/items'\n",
    )];
    let [inline, _] = in_class("urls.find(n)", "", "", "from urls import urls", &urls);
    assert_eq!(inline, ["urls.find(n)"]);
    // The object of the helper is that of the caller.
    let url = "    def __init__(self):\n        self.host = 'http://beta'\n\n    def url(self):\n        return f'{self.host}/items'\n";
    let got = in_class("self.url()", "", url, "", &[]);
    assert_eq!(got, [[URL], [URL]]);
}

/// `call` after some constants, in a function with the parameters `v` and `cache`.
fn glued(call: &str) -> Vec<String> {
    let names = "import requests\n\nBASE = 'http://beta'\nPATH = '/items'\nKEY = 'items'\nSLASH = 'http://beta/'\n\ndef make():\n    return 'http://beta/items'\n";
    let code = format!("{names}\ndef go(v, cache):\n    {call}\n");
    targets(&[("svc/client.py", &code)])
}

/// The slash of a URL can be in the values only (#322).
#[test]
fn parts_glued_without_a_slash() {
    for (url, expected) in [
        ("f'{BASE}{PATH}'", URL),
        ("f'{BASE}{PATH}{v.query}'", "http://beta/items{v.query}"),
        ("f'{BASE}' + PATH", URL),
        ("BASE + f'{PATH}'", URL),
        ("f'{v.base}{PATH}'", "{v.base}/items"),
        ("f'{v.scheme}{v.host}{PATH}'", "{v.scheme}{v.host}/items"),
        ("f'{BASE}'", "http://beta"),
        ("f'{make()}'", URL),
    ] {
        assert_eq!(glued(&format!("requests.get({url})")), [expected], "{url}");
    }
    let default = "os.getenv('BASE', 'http://beta')";
    for (base, expected) in [
        ("os.environ['BASE']", "{os.environ['BASE']}"),
        (default, default),
    ] {
        let code = format!(
            "BASE = {base}\n\ndef go(v):\n    requests.get(f'{{BASE}}{{v.path}}')\n    requests.get(f'{{BASE}}{{PATH}}')\n\nPATH = '/items'\n"
        );
        let found = targets(&[("svc/client.py", &code)]);
        assert_eq!(found, [format!("{expected}/items")]);
    }
    let wrapper = "BASE = 'http://beta'\n\ndef fetch(path):\n    requests.get(f'{BASE}{path}')\n\nfetch('/items')\n";
    assert_eq!(targets(&[("svc/client.py", wrapper)]), [URL]);
    let module = "from urllib.request import urlopen\n\nBASE = 'http://beta'\nPATH = '/items'\nurlopen(f'{BASE}{PATH}')\n";
    assert_eq!(targets(&[("svc/client.py", module)]), [URL]);
}

#[test]
fn glued_parts_that_are_no_url() {
    for key in [
        "f'{v.a}{v.b}'",
        "f'{KEY}'",
        "f'user:{v.id}'",
        "KEY + '_key'",
        "KEY + f'{v.id}_key'",
        "f'page:{BASE}{PATH}'",
        "f'{v.id}:{PATH}'",
        "f'{BASE}{v.path}'",
        "f'page_{BASE}{PATH}'",
        "f'{v.id}{BASE}{PATH}'",
        "f'page:{v.id}{PATH}'",
        "f'{SLASH}{v.path}'",
        "f'page:{make()}'",
    ] {
        assert!(glued(&format!("cache.get({key})")).is_empty(), "{key}");
    }
    let body = "KEY = 'items'\n\nclass C:\n    x = conf.get(f'{KEY}{KEY}')\n";
    assert!(targets(&[("svc/client.py", body)]).is_empty());
}
