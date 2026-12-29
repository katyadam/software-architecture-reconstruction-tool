//! Texts built with `format`, `%` and `replace`, and local environment defaults (#182).

use super::python_attributes::evaluated;

/// Targets and topics in a file that has `before` and then `body` in a function.
fn found(before: &str, body: &str) -> Vec<String> {
    let code = format!(
        "import os, requests\nproducer = KafkaProducer()\nHOST = 'http://beta'\n{before}\n\ndef go(item, d):\n    {body}\n"
    );
    let ir = evaluated(&[("svc/m.py", &code)]);
    let urls = ir.restcalls.into_iter().map(|call| call.target_uri);
    let edges = ir.message_edges.into_iter().map(|e| e.destination);
    urls.chain(edges).collect()
}

#[test]
fn as_a_variable_in_the_call_and_at_module_level() {
    for text in [
        "'{}/items'.format(HOST)",
        "'{h}/items'.format(h=HOST)",
        "'http://{}/items'.format('beta')",
        "TEXT.format(HOST)",
        "'%s/items' % HOST",
        "'%s%s' % (HOST, '/items')",
        "'%(h)s/items' % {'h': HOST}",
        "'http://z/items'.replace('z', 'beta')",
        "(HOST + '/').rstrip('/') + '/items'",
        "'/'.join([HOST, 'items'])",
    ] {
        let before = "TEXT = '{}/items'\n";
        let local = format!("url = {text}\n    requests.get(url)");
        let module = format!("{before}URL = {text}");
        for got in [
            found(before, &local),
            found(before, &format!("requests.get({text})")),
            found(&module, "requests.get(URL)"),
        ] {
            assert_eq!(got, ["http://beta/items"], "{text}");
        }
    }
}

#[test]
fn an_unknown_value_is_a_hole() {
    for text in [
        "f'{HOST}/items/{item}'",
        "'{}/items/{}'.format(HOST, item)",
        "'%s/items/%s' % (HOST, item)",
        "'http://beta/items/ID'.replace('ID', item)",
    ] {
        let got = found("", &format!("requests.get({text})"));
        assert_eq!(got, ["http://beta/items/{item}"], "{text}");
    }
}

#[test]
fn a_sum_with_an_unknown_part_is_a_text_with_a_hole() {
    let before = "def text(v):\n    return repr(v)";
    for (sum, expected) in [
        (
            "HOST + '/items/' + str(item)",
            "http://beta/items/{unknown()}",
        ),
        ("d.rstrip('/') + '/items'", "{d()}/items"),
        ("d.strip().removesuffix('/') + '/items'", "{d()}/items"),
        ("text(d).rstrip('/') + '/items'", "{rstrip()}/items"),
        ("d.strip() + item + '/items'", "{d()}{item()}/items"),
        (
            "(HOST + '/').removesuffix('/') + '/items'",
            "http://beta/items",
        ),
    ] {
        let variable = format!("url = {sum}\n    requests.get(url)");
        for body in [variable, format!("requests.get({sum})")] {
            assert_eq!(found(before, &body), [expected], "{body}");
        }
    }
    // The hole is for the value that the name had.
    let rebound = "url = d + '/items'\n    d = 'http://z'\n    requests.get(url)";
    assert_eq!(found("", rebound), ["{d()}/items"]);
    // A number is no text, and a topic has to be known.
    for number in ["1", "1_000", "0x10"] {
        let get = format!("n = item + {number}\n    requests.get(f'/items/{{n}}')");
        assert_eq!(found("", &get), ["/items/{n}"], "{number}");
    }
    let topic = found("", "topic = d + '-x'\n    producer.send(topic, b'1')");
    assert!(!topic.iter().any(|name| name.contains("-x")), "{topic:?}");
}

/// As with an f-string in the constructor.
#[test]
fn an_object_made_with_an_unknown_base_keeps_the_path() {
    let class = "class K:\n    def __init__(self, host):\n        self.b = 'http://' + host\n\n    def load(self):\n        requests.get(self.b + '/items')";
    let got = found(class, "K(d.url).load()");
    assert_eq!(got, ["http://{host()}/items"]);
}

#[test]
fn a_function_that_gets_the_path() {
    for text in ["'{}{}'.format(HOST, path)", "'%s%s' % (HOST, path)"] {
        let wrapper = format!("def call(path):\n    requests.get({text})");
        assert_eq!(found(&wrapper, "call('/items')"), ["http://beta/items"]);
        let helper = format!("def url_of(path):\n    return {text}");
        let got = found(&helper, "requests.get(url_of('/items'))");
        assert_eq!(got, ["http://beta/items"]);
        let got = found(&helper, "requests.get('{}/x/{}'.format(HOST, d.pop(item)))");
        assert_eq!(got, ["http://beta/x/{unknown()}"]);
        // `key` is a variable of the helper, not of the function that calls it.
        let helper = "def url_of(n):\n    key = hash(n)\n    return '{}/{}'.format(HOST, key)";
        let got = found(helper, "key = 'a'\n    requests.get(url_of(1))");
        assert_eq!(got, ["http://beta/{key()}"]);
    }
}

#[test]
fn names_in_a_helper_and_an_object() {
    let helper = "def url_of(name):\n    return (HOST + '/{name}/x').format(name='items')";
    let got = found(helper, "requests.get(url_of('other'))");
    assert_eq!(got, ["http://beta/items/x"]);
    let mixed = "def url_of(base, n):\n    return (f'{base}/items' + '/{}').format(n)";
    let got = found(mixed, "requests.get(url_of('http://beta', 1))");
    assert_eq!(got, ["http://beta/items/1"]);
    let unknown = "def new_id(x):\n    return uuid4()";
    let got = found(
        unknown,
        "requests.get('{}/items/{}'.format(HOST, new_id(item)))",
    );
    assert_eq!(got, ["http://beta/items/{unknown()}"]);
    let class = "class A:\n    def __init__(self):\n        self.url = 'http://{host}/items'\n    def load(self):\n        requests.get(self.url.format(host='beta'))\n\nA().load()";
    assert_eq!(found(class, "pass"), ["http://beta/items"]);
}

#[test]
fn a_loop_does_not_run_twice_in_one_step() {
    let body =
        "url = HOST\n    for p in d:\n        url = '%s/%s' % (url, p)\n    requests.get(url)";
    let mut got = found("", body);
    got.sort();
    assert_eq!(got, ["http://beta", "http://beta/{p}"]);
}

#[test]
fn a_name_that_extends_itself() {
    for text in ["'%s/items' % d", "'{}/items'.format(d)", "f'{d}/items'"] {
        let body = format!("d = {text}\n    requests.get(d)");
        assert_eq!(found("", &body), ["{d}/items"], "{text}");
    }
    let body = "url = 'http://b'\n    if d:\n        url = f'{url}/v2'\n    requests.get(url)";
    assert!(found("", body).contains(&"http://b/v2".to_string()));
}

#[test]
fn no_url() {
    for body in [
        "d.get('items:{}'.format(item))",
        "d.get('%s:%s' % (HOST, item))",
        "d.get('SELECT a FROM b WHERE c = %s' % item)",
        "d.delete('{}{}'.format(item, d))",
    ] {
        assert!(found("", body).is_empty(), "{body}");
    }
}

#[test]
fn a_method_of_a_class_is_no_text_method() {
    let class =
        "class F:\n    @staticmethod\n    def format(path):\n        return 'http://own' + path";
    let got = found(class, "requests.get(F.format('/items'))");
    assert_eq!(got, ["http://own/items"]);
    let got = found(class, "requests.get('{}/items'.format(HOST))");
    assert_eq!(got, ["http://beta/items"]);
}

#[test]
fn a_local_lookup_has_its_default() {
    for lookup in [
        "os.getenv('B', 'http://beta')",
        "os.environ.get('B', 'http://beta')",
    ] {
        let local = format!("base = {lookup}\n    requests.get(f'{{base}}/items')");
        let direct = format!("requests.get('{{}}/items'.format({lookup}))");
        for body in [local, direct] {
            assert_eq!(found("", &body), ["http://beta/items"], "{body}");
        }
    }
}

#[test]
fn a_default_that_names_no_host_is_no_value() {
    let body = "base = os.getenv('B', 'http://localhost:80')\n    requests.get(f'{base}/items')";
    assert_eq!(found("", body), ["{base}/items"]);
    let body = "base = os.getenv('B', '')\n    requests.get(f'{base}/items')";
    assert_eq!(found("", body), ["{base}/items"]);
}

#[test]
fn a_topic_with_an_unknown_part_is_unresolved() {
    for text in [
        "'%s.events' % os.environ['S']",
        "'{}.events'.format(os.environ['S'])",
    ] {
        let code = format!(
            "import os\nproducer = KafkaProducer()\nT = {text}\n\ndef go(v):\n    producer.send(T, v)\n"
        );
        let ir = evaluated(&[("svc/m.py", &code)]);
        assert_eq!(ir.message_edges[0].unresolved.len(), 1, "{text}");
    }
    let code = "producer = KafkaProducer()\nclass T:\n    A = '{a}.events'\n\ndef go(v):\n    producer.send(T.A, v)\n";
    let ir = evaluated(&[("svc/m.py", code)]);
    assert!(ir.message_edges[0].unresolved.is_empty());
}

#[test]
fn topics() {
    for text in [
        "'orders.{}'.format(R)",
        "'orders.%s' % R",
        "'X.eu'.replace('X', 'orders')",
    ] {
        let got = found("R = 'eu'", &format!("t = {text}\n    producer.send(t, d)"));
        assert_eq!(got, ["orders.eu"], "{text}");
        let got = found(&format!("R = 'eu'\nT = {text}"), "producer.send(T, d)");
        assert_eq!(got, ["orders.eu"], "{text}");
    }
}
