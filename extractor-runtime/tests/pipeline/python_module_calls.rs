//! REST calls in the code of a Python module, not in a function (#239).

use super::python_attributes::evaluated;

/// Targets of the calls in `code`, sorted. `B` is the address of a service, `G` of another one.
fn targets(code: &str) -> Vec<String> {
    let code =
        format!("import httpx\nimport requests\n\nB = 'http://beta'\nG = 'http://gamma'\n{code}\n");
    let calls = evaluated(&[("svc/m.py", &code)]).restcalls.into_iter();
    let mut targets: Vec<_> = calls.map(|call| call.target_uri).collect();
    targets.sort();
    targets
}

const BETA: &str = "http://beta/items";
const GAMMA: &str = "http://gamma/items";

#[test]
fn places_in_the_module() {
    for code in [
        "r = requests.get(B + '/items')",
        "if __name__ == '__main__':\n    requests.get(f'{B}/items')",
        "f = lambda: requests.get(B + '/items')",
        "@d(requests.get(B + '/items'))\ndef g():\n    pass",
        "with open('x') as f:\n    f.write(requests.get(B + '/items').text)",
        "for i in range(3):\n    requests.get(B + '/items')",
        "while requests.get(B + '/items').ok:\n    pass",
        "try:\n    requests.get(B + '/items')\nexcept Exception:\n    pass",
        "xs = [requests.get(B + '/items') for i in range(3)]",
        "requests.request('GET', B + '/items')",
    ] {
        assert_eq!(targets(code), [BETA], "{code}");
    }
}

#[test]
fn calls_of_a_library() {
    for code in [
        "s = requests.Session()\ns.get(B + '/items')",
        "with requests.session() as s:\n    s.get(B + '/items')",
        "s = None\ns = s or requests.Session()\ns.get(B + '/items')",
        "requests.Session().get(B + '/items')",
        "s = httpx.Client(proxy=p) if p else httpx.Client()\ns.get(B + '/items')",
        "for i in range(3):\n    with requests.Session() as s:\n        s.get(B + '/items')",
        "from requests_toolbelt.sessions import BaseUrlSession\ns = BaseUrlSession(B)\ns.get(B + '/items')",
        "s = requests.Session()\nwith s as c:\n    c.get(B + '/items')",
        "s = requests.Session()\ns.get(B + '/items')\nnames = [s for s in ('a', 'b')]\nf = lambda s: s.x",
        "import httpx as h\nh.get(B + '/items')",
        "from requests import get as fetch, Session\nSession().get(B + '/items')",
        "from requests import get\nget(B + '/items')",
        "import aiohttp\nasync with aiohttp.ClientSession() as s:\n    await s.get(B + '/items')",
        "try:\n    import requests\nexcept ImportError:\n    requests = None\nrequests.get(B + '/items')",
    ] {
        assert_eq!(targets(code), [BETA], "{code}");
    }
}

#[test]
fn other_receivers() {
    for code in [
        "cache = {}\ncache.get('/items')\ncache.get(B + '/items')",
        "{'a/b': 1}.get('a/b')",
        "router.get('/items')(print)",
        "@app.get('/items')\ndef g():\n    pass",
        "client = TestClient(app)\nclient.get('/items')",
        "from aiohttp import web\nweb.get('/items', handler)",
        "import requests_mock\nrequests_mock.Mocker().get(B + '/items')",
        "requests = {}\nrequests.get('/items')",
        "f = lambda s: s.get('/items')",
        "s = requests.Session()\nf = lambda s: s.get('/items')",
        "s = requests.Session()\ns = {}\ns.get('a/b')",
        "f = lambda requests: requests.get('a/b')",
        "from app.cache import get\ndef f():\n    from requests import get\nget('/items')",
        "requests, n = load()\nrequests.get('a/b')",
        "h = httpx.Headers(raw)\nh.get('x/y')",
        "import aiohttp.web as web\nweb.get('/items', handler)",
    ] {
        assert!(targets(code).is_empty(), "{code}");
    }
    let result = "data = requests.get(B + '/items').json()\ndata.get('a/b')";
    assert_eq!(targets(result), [BETA]);
}

#[test]
fn values_at_the_call() {
    let get = "requests.get(url + '/items')";
    for (code, expected) in [
        (format!("url = G\nurl = B\n{get}\nurl = G"), &[BETA][..]),
        (
            format!("for url in ['http://beta', 'http://gamma']:\n    {get}"),
            &[BETA, GAMMA],
        ),
        (
            format!("url = G\nwhile True:\n    url = B\n    {get}"),
            &[BETA],
        ),
        (
            format!("while True:\n    url = B\n    break\n{get}"),
            &[BETA],
        ),
        (
            format!("match x:\n    case 1:\n        url = B\n        {get}"),
            &[BETA],
        ),
        (
            format!("try:\n    x()\nexcept E:\n    pass\nelse:\n    url = B\n    {get}"),
            &[BETA],
        ),
        (
            format!("try:\n    x()\nfinally:\n    url = B\n    {get}"),
            &[BETA],
        ),
        (
            format!(
                "url = G\ntry:\n    while True:\n        url = B\n        break\nfinally:\n    {get}"
            ),
            &[BETA, GAMMA],
        ),
        (
            format!("from x import f\ng = f\nurl = B\n{get}\nurl = G"),
            &[BETA],
        ),
        (
            "from x import f\ng = f\nrequests.get(B.rstrip('/') + '/items')".to_string(),
            &[BETA],
        ),
        (
            format!("if os.x:\n    url = B\nelse:\n    url = G\n{get}"),
            &[BETA, GAMMA],
        ),
    ] {
        assert_eq!(targets(&code), expected, "{code}");
    }
}

#[test]
fn loops_do_not_change_constants() {
    let code = "url = B\nfor url in ['http://gamma']:\n    pass\n\ndef go():\n    requests.get(url + '/items')";
    assert_eq!(targets(code), [BETA]);
    let user = "import requests\nimport conf\n\ndef go():\n    requests.get(conf.url + '/items')\n";
    for change in [
        "for url in ['http://gamma']:\n    pass",
        "try:\n    x = 1\nexcept E:\n    for i in x:\n        url = 'http://gamma'",
    ] {
        let conf = format!("url = 'http://beta'\n{change}\n");
        let ir = evaluated(&[("svc/m.py", user), ("svc/conf.py", &conf)]);
        assert_eq!(ir.restcalls[0].target_uri, BETA, "{change}");
    }
}

#[test]
fn the_module_is_the_calling_function() {
    let ir = evaluated(&[(
        "svc/m.py",
        "import requests\n\nrequests.get('http://beta/items')\n",
    )]);
    let [call] = &ir.restcalls[..] else {
        panic!("one call");
    };
    let callable = ir.callables.iter().find(|c| c.hash == call.function_hash);
    assert_eq!(callable.map(|c| &c.name), Some(&call.function_name));
}
