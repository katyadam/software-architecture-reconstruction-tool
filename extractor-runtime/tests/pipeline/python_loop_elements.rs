//! Calls in a loop over the elements of a Python literal (#90).

use super::{
    python_topic_expressions::{destinations, edges},
    python_url_helpers::targets,
};

const HEAD: &str = "import requests\nSERVICES = [{'n': 'b', 'url': 'http://b'}, {'n': 'g', \"url\": 'http://g'}]\nURLS = {'b': 'http://b', 'g': 'http://g'}\nPAIRS = [('b', 'http://b'), ('g', 'http://g')]\nMIXED = [{'url': 'http://b'}, {'url': load()}, {'n': 'g'}, {**MORE}]\n";

/// The known targets of the calls in `body`, a function after `HEAD`.
fn known(body: &str) -> Vec<String> {
    let code = format!(
        "{HEAD}\ndef f(x):\n    {}\n",
        body.replace("GET(", "requests.get(")
    );
    let mut found = targets(&[("svc/client.py", &code)]);
    found.retain(|uri| uri.starts_with("http"));
    found.sort();
    found
}

#[test]
fn one_value_of_each_element() {
    for body in [
        "for s in SERVICES:\n        GET(s['url'] + '/x')",
        "for s in SERVICES:\n        GET(f\"{s['url']}/x\")",
        "for s in SERVICES:\n        u = s[\"url\"]\n        GET(u + '/x')",
        "for s in SERVICES:\n        x[s['n']] = GET(s['url'] + '/x')",
        "for n, u in PAIRS:\n        GET(u + '/x')",
        "for u in URLS.values():\n        GET(u + '/x')",
        "for n, u in URLS.items():\n        GET(f'{u}/x')",
        "return [GET(s['url'] + '/x') for s in SERVICES]",
        "for s in x:\n        GET(s['url'] + '/x')\n    for s in SERVICES:\n        GET(s['url'] + '/x')",
    ] {
        assert_eq!(known(body), ["http://b/x", "http://g/x"], "{body}");
    }
    let helper =
        "def call(u):\n        GET(u + '/x')\n    for s in SERVICES:\n        call(s['url'])";
    assert_eq!(known(helper), ["http://b/x", "http://g/x"]);
    let whole = "for s in [{'url': 'http://b/x'}]:\n        GET(s['url'])";
    assert_eq!(known(whole), ["http://b/x"]);
    let mixed = "for s in MIXED:\n        GET(s['url'] + '/x')";
    assert_eq!(known(mixed), ["http://b/x"]);
}

#[test]
fn unknown_values() {
    for body in [
        // Two values of one element.
        "for h, p in PAIRS:\n        GET(p + h)",
        "for s in SERVICES:\n        u = s['url']\n        GET(u + '/' + s['n'])",
        // Not every element gets there.
        "for s in SERVICES:\n        if s['url'] != x:\n            GET(s['url'] + '/x')",
        "for s in SERVICES:\n        ok = s['n']\n        if ok:\n            GET(s['url'] + '/x')",
        // Changed elements.
        "for s in SERVICES:\n        s['url'] = x\n        GET(s['url'] + '/x')",
        "for s in SERVICES:\n        s.update(x)\n        GET(s['url'] + '/x')",
        "for s in SERVICES:\n        s['url'] = x\n    for s in SERVICES:\n        GET(s['url'] + '/x')",
        "for s in SERVICES:\n        s[x] = x\n        GET(s['url'] + '/x')",
        "for i, s in enumerate(SERVICES):\n        s['url'] = x\n    for s in SERVICES:\n        GET(s['url'] + '/x')",
        "for u in {'b': 'http://b', **x}.values():\n        GET(u + '/x')",
        "for s in [{'a-b': 'http://b', 'a_b': 'http://g'}]:\n        GET(s['a-b'])\n        GET(s['a_b'])",
        "for h, p in PAIRS:\n        print(GET(h + p))",
        "for s in [{'a-b': 'http://b', 'a.b': 'http://g'}]:\n        GET(s['a-b'])\n        GET(s['a.b'])",
        "for n, u in [x['http://b']]:\n        GET(u + '/x')",
        "rows = SERVICES.copy()\n    for r in rows:\n        r['url'] = x\n    for s in SERVICES:\n        GET(s['url'] + '/x')",
        "for u in URLS.values():\n        u = x\n        GET(u + '/x')",
        // Behind the loop.
        "for s in SERVICES:\n        print(s['url'])\n    GET(s['url'] + '/x')",
        "for n, u in PAIRS:\n        print(u)\n    GET(u + '/x')",
        "for s in x:\n        GET(s['url'] + '/x')",
    ] {
        assert_eq!(known(body), [""; 0], "{body}");
    }
}

#[test]
fn lists_longer_than_the_generated_uris() {
    let list = "('n', 'http://b'), ".repeat(257);
    let body = format!("for n, u in [{list}]:\n        GET(u + '/x')");
    assert_eq!(known(&body), [""; 0]);
}

/// What a loop does with its elements does not count for another one over an equal literal.
#[test]
fn equal_literals() {
    let list = "[{'url': 'http://b'}, {'url': 'http://g'}]";
    let body = format!(
        "for s in {list}:\n        s['url'] = x\n    for s in {list}:\n        GET(s['url'] + '/x')"
    );
    assert_eq!(known(&body), ["http://b/x", "http://g/x"]);
}

/// Its own elements are read in the loop that gives them values.
#[test]
fn elements_in_the_list_itself() {
    let body = "s = x\n    for u in [s['a'], x['b'], 'http://b']:\n        s['a'] + u\n        GET(u + '/x')\n    for s in [s['url'], s['n']]:\n        GET(s['url'] + '/x')";
    assert_eq!(known(body), ["http://b/x"]);
}

#[test]
fn topics() {
    let code = "P = KafkaProducer()\n\ndef go(v):\n    for n, t in {'o': 'orders', 'p': 'payments'}.items():\n        P.send(t, v)\n";
    let found = destinations(edges(&[("svc/s.py", code)], &[]));
    assert_eq!(found, ["orders", "payments"]);
}
