//! Objects that a call gives, without a name or from a factory (#316, #309).

use super::python_attributes::evaluated;

const CLIENT: &str = "import requests

class C:
    def __init__(self, base):
        self.base = base

    def get(self, p):
        return requests.get(self.base + p)

    def load(self):
        return requests.get(self.base + '/load')

    def auth(self):
        return self

    def __enter__(self):
        return self

    @classmethod
    def build(cls, b):
        return cls(b)

    @staticmethod
    def create(b):
        return C(b)

def make(b):
    return C(b)

def local(b):
    c = C(b)
    return c

def outer(b):
    return make(b)
";

/// The URLs with a path that `go` passes, the body of a function, or that of `load`.
fn urls(code: &str, go: &str) -> Vec<String> {
    let body = go.replace('\n', "\n    ");
    let code = format!("{code}\ndef go(n):\n    {body}\n");
    let calls = evaluated(&[("svc/m.py", &code)]).restcalls.into_iter();
    let urls = calls.map(|call| call.target_uri);
    let mut urls: Vec<_> = urls
        .filter(|url| !url.ends_with('p') && !url.ends_with("{p}"))
        .collect();
    urls.sort();
    urls
}

const FORMS: [&str; 9] = [
    "C(<>)",
    "C(base=<>)",
    "make(<>)",
    "local(<>)",
    "outer(<>)",
    "C.build(<>)",
    "C.create(<>)",
    "C(<>).auth()",
    "make(<>).auth().auth()",
];

#[test]
fn a_method_on_the_result_of_a_call() {
    for form in FORMS {
        let made = |base: &str| form.replace("<>", &format!("'http://{base}'"));
        let (a, b) = (made("a"), made("b"));
        for (go, expected) in [
            (format!("{a}.get('/x')"), &["http://a/x"] as &[_]),
            (format!("c = {a}\nc.get('/x')"), &["http://a/x"]),
            (format!("with {a} as c:\n    c.get('/x')"), &["http://a/x"]),
            // Each call has its own object.
            (
                format!("{a}.get('/x')\n{b}.get('/y')"),
                &["http://a/x", "http://b/y"],
            ),
            (
                format!("c = {a}\nd = {b}\nc.get('/x')\nd.get('/y')"),
                &["http://a/x", "http://b/y"],
            ),
        ] {
            let found = urls(CLIENT, &go);
            let found = found.into_iter().filter(|url| !url.ends_with("/load"));
            assert_eq!(found.collect::<Vec<_>>(), expected, "{go}");
        }
        let go = format!("{a}.load()");
        assert!(
            urls(CLIENT, &go).contains(&"http://a/load".to_string()),
            "{go}"
        );
    }
}

#[test]
fn a_factory_with_several_results() {
    let factory = "\ndef pick(x):\n    if x:\n        return C('http://a')\n    return <>\n";
    for (other, expected) in [
        (
            "C('http://b')",
            &["http://a/x", "http://b/x", "http://c/y"] as &[_],
        ),
        ("None", &["http://a/x", "http://c/y"]),
        ("read(x)", &["http://a/x", "http://c/y"]),
        ("C(read(x))", &["http://c/y", "{self.base}/x"]),
    ] {
        let code = format!("{CLIENT}{}", factory.replace("<>", other));
        let found = urls(&code, "pick(n).get('/x')\nC('http://c').get('/y')");
        let found = found.into_iter().filter(|url| !url.ends_with("/load"));
        assert_eq!(found.collect::<Vec<_>>(), expected, "{other}");
    }
}

#[test]
fn a_result_that_is_not_known() {
    for go in [
        "C(read()).get('/x')",
        "make(read()).get('/x')",
        "read('http://a').get('/x')",
        "with read('http://a') as c:\n    c.get('/x')",
    ] {
        let found = urls(CLIENT, go);
        assert!(
            !found.iter().any(|url| url.contains("//")),
            "{go}: {found:?}"
        );
    }
}

const SENDER: &str = "producer = KafkaProducer()

class C:
    def __init__(self, topic):
        self.topic = topic

    def send(self, v):
        <>

    def join(self, end, v):
        producer.send(self.topic + end, v)

def make(b):
    return C(b)

def emit(topic, v):
    producer.send(topic, v)
";

/// The topics that are known for `go`, where `send` runs `body`.
fn topics(body: &str, go: &str) -> Vec<String> {
    let go = go.replace('\n', "\n    ");
    let code = format!("{}\ndef go(n):\n    {go}\n", SENDER.replace("<>", body));
    let edges = evaluated(&[("svc/m.py", &code)]).message_edges.into_iter();
    let known = edges.filter(|edge| edge.unresolved.is_empty());
    let mut topics: Vec<_> = known.map(|edge| edge.destination).collect();
    topics.sort();
    topics
}

#[test]
fn an_attribute_as_an_argument_of_a_wrapper() {
    for body in [
        "emit(self.topic, v)",
        "t = self.topic\n        emit(t, v)",
        "emit(topic=self.topic, v=v)",
    ] {
        for go in [
            "C('a').send(n)",
            "make('a').send(n)",
            "c = make('a')\nc.send(n)",
        ] {
            assert_eq!(topics(body, go), ["a"], "{body} {go}");
        }
        assert_eq!(topics(body, "C('a').send(n)\nC('b').send(n)"), ["a", "b"]);
        assert_eq!(topics(body, "C(read()).send(n)"), Vec::<String>::new());
    }
}

#[test]
fn a_topic_of_the_object_and_the_call() {
    let go = "C('a').join('x', n)\nmake('b').join('y', n)\nc = C('c')\nc.join('z', n)";
    assert_eq!(topics("pass", go), ["ax", "by", "cz"]);
}
