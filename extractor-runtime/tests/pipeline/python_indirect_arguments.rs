//! Objects that a function fills with `setattr` (#302), and values that reach a function through
//! an executor or `*args` (#324).

use super::{
    default_destinations::edges,
    python_attribute_forms::{CONF, is_known, is_unknown, used},
    python_attributes::evaluated,
};

const FILL: &str =
    "def fill(s, values):\n    for k, v in values.items():\n        setattr(s, k, v)\n";
const GO: &str = "\n\ndef go(v):\n    <USE:conf.base>\n";

#[test]
fn an_object_that_a_function_fills() {
    let own = |call: &str| format!("{CONF}\n{FILL}\nconf = Conf('a')\n{call}{GO}");
    for call in [
        "fill(conf, {'base': 'b'})",
        "fill(values={'base': 'b'}, s=conf)",
        "def start():\n    fill(conf, {'base': 'b'})",
    ] {
        is_unknown(&own(call), &[]);
    }
    let fill = FILL.replace("values)", "**values)");
    let code = format!("{CONF}\n{fill}\nconf = Conf('a')\nfill(conf, **load()){GO}");
    is_unknown(&code, &[]);
    let local = "def go(v):\n    conf = Conf('a')\n    fill(conf, v)\n    <USE:conf.base>\n";
    is_unknown(&format!("{CONF}\n{FILL}\n{local}"), &[]);
    for body in ["s.__dict__.update(values)", "vars(s).update(values)"] {
        let fill = format!("def fill(s, values):\n    {body}\n");
        let code = format!("{CONF}\n{fill}\nconf = Conf('a')\nfill(conf, {{}}){GO}");
        is_unknown(&code, &[]);
    }
    for (import, call) in [
        ("from util import fill as f", "f(conf, {})"),
        ("import util", "util.fill(conf, {})"),
    ] {
        let code = format!("{import}\n{CONF}\nconf = Conf('a')\n{call}{GO}");
        is_unknown(&code, &[("svc/util.py", FILL)]);
    }
}

#[test]
fn an_object_that_its_constructor_hands_on() {
    let class = "class C:\n    def __init__(self):\n        self.base = 'a'\n        fill(self, {})\n\n    def go(self, v):\n        <USE:self.base>\n\nC()\n";
    // A topic keeps the value, also where the constructor has the `setattr` itself.
    let urls = |class: &str| {
        let [urls, _] = used(&format!("{FILL}\n{class}"), &[]);
        urls
    };
    assert_eq!(urls(class), ["{self.base}/items"]);
    assert_eq!(urls(&class.replace("fill(", "print(")), ["a/items"]);
}

#[test]
fn an_object_filled_by_its_alias() {
    let conf = format!("{CONF}\nconf = Conf('a')\nother = Conf('b')\n");
    let go = format!("from conf import conf{GO}");
    let load = |name: &str| {
        format!("from conf import {name} as s\n\nfor k, v in x.items():\n    setattr(s, k, v)\n")
    };
    let (own, other) = (load("conf"), load("other"));
    is_unknown(&go, &[("svc/conf.py", &conf), ("svc/load.py", &own)]);
    is_known(&go, &[("svc/conf.py", &conf), ("svc/load.py", &other)]);
}

#[test]
fn other_objects_stay_known() {
    for rest in [
        "other = Conf('b')\nfill(other, {})",
        "def put(item, data):\n    fill(item, data)",
        "def put(db, data):\n    conf = db.find(1)\n    fill(conf, data)",
        "def put(db):\n    fill(db.find(1), conf)",
        "class Item:\n    def __init__(self, data):\n        fill(self, data)",
        "def name(s, v):\n    setattr(s, 'name', v)\n\nname(conf, 1)",
        "def make(s):\n    s = Conf('b')\n    setattr(s, x, 1)\n\nmake(conf)",
    ] {
        is_known(
            &format!("{CONF}\n{FILL}\nconf = Conf('a')\n{rest}{GO}"),
            &[],
        );
    }
}

/// The targets of the requests and the topics where `go` runs `body`.
fn found(body: &str) -> Vec<String> {
    let before = "import requests\nfrom aiohttp import web\nfrom store import cache, put\nproducer = KafkaProducer()\nURLS = ['http://a', 'http://b']\n\ndef fetch(url):\n    requests.get(url)\n\ndef load(host, path):\n    requests.get(host + path)\n\ndef send(topic, v):\n    producer.send(topic, v)\n\nclass C:\n    def fetch(self, url):\n        requests.get(url)\n\n    def run(self, pool):\n        <OWN>\n";
    let (own, body) = match body.contains("self.") {
        true => (body, "pass"),
        false => ("pass", body),
    };
    let code = before.replace("<OWN>", own);
    let code = format!("{code}\ndef go(pool, x):\n    {body}\n");
    let files = [("svc/m.py", code.as_str())];
    let calls = evaluated(&files).restcalls.into_iter();
    let mut found: Vec<_> = calls.map(|call| call.target_uri).collect();
    let topics = edges(&files).into_iter();
    found.extend(
        topics
            .filter(|e| e.unresolved.is_empty())
            .map(|e| e.destination),
    );
    found.retain(|value| value.starts_with("http:") || value == "orders");
    found.sort();
    found.dedup();
    found
}

#[test]
fn a_function_handed_to_an_executor() {
    for (body, expected) in [
        ("pool.submit(fetch, 'http://a')", &["http://a"] as &[_]),
        ("pool.submit(fetch, url='http://a')", &["http://a"]),
        ("pool.submit(load, 'http://a', '/x')", &["http://a/x"]),
        ("pool.submit(self.fetch, 'http://a')", &["http://a"]),
        ("pool.submit(requests.get, 'http://a')", &["http://a"]),
        ("pool.submit(send, 'orders', x)", &["orders"]),
        (
            "pool.map(fetch, ['http://a', 'http://b'])",
            &["http://a", "http://b"],
        ),
        ("return list(map(fetch, URLS))", &["http://a", "http://b"]),
        ("pool.map(fetch, ('http://a',), timeout=3)", &["http://a"]),
        ("pool.map(load, ['http://a'], ['/x'])", &[]),
        ("pool.submit(x, 'http://a')", &[]),
        ("pool.submit(x.get, '/a')", &[]),
        ("x.map(x.get, ['/a'])", &[]),
        ("x.submit('http://a')", &[]),
    ] {
        assert_eq!(found(body), expected, "{body}");
    }
}

#[test]
fn a_function_that_another_one_runs() {
    for (body, expected) in [
        (
            "asyncio.to_thread(fetch, 'http://a')",
            &["http://a"] as &[_],
        ),
        (
            "asyncio.to_thread(requests.get, 'http://a', timeout=5)",
            &["http://a"],
        ),
        ("to_thread(requests.get, url='http://a')", &["http://a"]),
        (
            "x.run_in_executor(None, requests.get, 'http://a')",
            &["http://a"],
        ),
        (
            "x.run_in_executor(pool, load, 'http://a', '/x')",
            &["http://a/x"],
        ),
        ("run_in_threadpool(self.fetch, 'http://a')", &["http://a"]),
        ("run_in_threadpool(send, 'orders', x)", &["orders"]),
        ("functools.partial(fetch, url='http://a')", &["http://a"]),
        (
            "x.run_in_executor(None, partial(requests.get, 'http://a'))",
            &["http://a"],
        ),
        ("partial(requests.get, timeout='http://a')", &[]),
        ("partial(load, 'http://a', path='/x')", &["http://a/x"]),
        // The rest comes later.
        ("partial(load, 'http://a')", &[]),
        ("partial(load, path='/x')", &[]),
        ("partial(cache.send, key='orders')", &[]),
        ("partial(requests.get, headers='/a', **x)", &[]),
        ("to_thread(web.get, '/a', x)", &[]),
        ("to_thread(x.get, 'http://a')", &[]),
        ("to_thread(cache.get, 'http://a')", &[]),
        ("to_thread(cache.store.get, 'http://a')", &[]),
        ("to_thread(put, 'http://a')", &[]),
        ("x.run_in_executor(requests.get, 'http://a')", &[]),
        ("x.run_in_executor()", &[]),
    ] {
        assert_eq!(found(body), expected, "{body}");
    }
}

#[test]
fn arguments_in_a_list() {
    for (body, expected) in [
        (
            "args = ['http://a']\n    fetch(*args)",
            &["http://a"] as &[_],
        ),
        (
            "args = ('http://a', '/x')\n    load(*args)",
            &["http://a/x"],
        ),
        (
            "args = ['/x']\n    load('http://a', *args)",
            &["http://a/x"],
        ),
        (
            "args = ['http://a']\n    pool.submit(fetch, *args)",
            &["http://a"],
        ),
        ("args = ['orders', x]\n    send(*args)", &["orders"]),
        ("fetch(*x)", &[]),
        (
            "args = ['http://a']\n    args[0] = x\n    fetch(*args)",
            &[],
        ),
        ("args = ['http://a']\n    args = x\n    fetch(*args)", &[]),
        (
            "args = ['http://a']\n    args.insert(0, x)\n    fetch(*args)",
            &[],
        ),
        ("fetch(*args)\n    args = ['http://a']", &[]),
        (
            "url = 'http://a'\n    args = [url]\n    fetch(*args)",
            &["http://a"],
        ),
        (
            "url = 'http://a'\n    args = [url]\n    url = 'http://b'\n    fetch(*args)",
            &[],
        ),
        (
            "fetch(*others)\n\ndef other():\n    others = ['http://a']",
            &[],
        ),
        (
            "pool.map(fetch, URLS)\n\ndef other():\n    URLS = ['http://c']",
            &["http://a", "http://b"],
        ),
        ("args = ['http://a', *x]\n    load(*args)", &[]),
    ] {
        assert_eq!(found(body), expected, "{body}");
    }
}
