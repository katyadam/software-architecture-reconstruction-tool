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

/// `code` after the class, and the URLs that `go` leads to.
#[test]
fn functions_that_give_objects_to_each_other() {
    for (code, go, expected) in [
        // It calls itself.
        (
            "def connect(n):\n    try:\n        return C('http://a')\n    except Exception:\n        c = connect(n - 1)\n        return c",
            "connect(3).get('/x')",
            &["http://a/x"] as &[_],
        ),
        (
            "class R(C):\n    def retry(self, n):\n        if n:\n            c = self.retry(n - 1)\n            return c\n        return self",
            "R('http://a').retry(3).get('/x')",
            &["http://a/x"],
        ),
        (
            "def f1(b):\n    return make(b)\n\ndef f2(b):\n    return f1(b)\n\ndef f3(b):\n    return f2(b)",
            "f3('http://a').get('/x')",
            &["http://a/x"],
        ),
        // Each object of a factory has its own calls.
        (
            "class F:\n    def __init__(self, h):\n        self.h = h\n\n    def client(self, p):\n        return C(self.h + p)",
            "F('http://a').client('/1').get('/x')\nF('http://b').client('/2').get('/y')",
            &["http://a/1/x", "http://b/2/y"],
        ),
        // Both sides of a condition.
        (
            "def pick(x, y):\n    if x:\n        return C('http://a')\n    return C('http://b') if y else C('http://c')",
            "pick(n, 1).get('/x')",
            &["http://a/x", "http://b/x", "http://c/x"],
        ),
        // The module calls the factory too.
        (
            "conf = C('http://a')\n\ndef again():\n    return C(conf.base)\n\nclient = again()",
            "again().get('/x')\nC('http://b').get('/y')",
            &["http://a/x", "http://b/y"],
        ),
        // They call each other, and code runs both.
        (
            "def f(n):\n    if n:\n        return g(n - 1)\n    return C('http://a')\n\ndef g(n):\n    return f(n)",
            "c = f(1)\nc.get('/x')\nd = g(1)\nd.get('/y')",
            &["http://a/x", "http://a/y"],
        ),
        (
            "class D(C):\n    @classmethod\n    def build(cls, b):\n        return super().build(b)",
            "D.build('http://a').get('/x')",
            &["http://a/x"],
        ),
        (
            "class D(C):\n    @classmethod\n    def build(cls, b):\n        return C.build(b)",
            "D.build('http://a').get('/x')",
            &["http://a/x"],
        ),
        // `cls` is a variable.
        (
            "class D:\n    def mk(self, b):\n        cls = C\n        return cls(b)",
            "c = D().mk('http://a')\nc.get('/x')",
            &["/x"],
        ),
        // `Depends` calls it without arguments.
        (
            "def mk(b='http://a'):\n    return C(b)\n\ndef other(c: C = Depends(mk)):\n    c.get('/x')",
            "mk('http://b').get('/y')",
            &["http://b/y", "{self.base}/x"],
        ),
        // One `__enter__` only refuses.
        (
            "class G(C):\n    def __enter__(self):\n        raise TypeError('x')\n\n    async def __aenter__(self):\n        return self",
            "async with G('http://a') as c:\n    c.get('/x')\nasync with G('http://b') as d:\n    d.get('/y')",
            &["http://a/x", "http://b/y"],
        ),
        // It enters something else.
        (
            "class G(C):\n    def __enter__(self):\n        return read()\n\n    async def __aenter__(self):\n        return self",
            "with G('http://a') as c:\n    c.get('/x')",
            &["/x"],
        ),
        // The caller can pass any other one.
        (
            "def other(make):\n    c = make('http://a')\n    c.get('/x')",
            "pass",
            &["/x"],
        ),
        // Over several lines.
        (
            "",
            "(make('http://a')\n    .auth()\n    .get('/x'))\n(C('http://b')\n    .get('/y'))",
            &["http://a/x", "http://b/y"],
        ),
    ] {
        let found = urls(&format!("{CLIENT}\n{code}\n"), go);
        let found = found.into_iter().filter(|url| !url.ends_with("/load"));
        let found: Vec<_> = found.collect();
        assert_eq!(
            found, expected,
            "{code}
{go}"
        );
    }
}

#[test]
fn makers_that_a_subclass_inherits_or_replaces() {
    let fixed = "class Sub(C):\n    def __init__(self, base):\n        self.base = base\n        self.fixed = 'http://fixed'\n\n    def fix(self):\n        return requests.get(self.fixed + '/x')";
    let again = "    @classmethod\n    def again(cls, b):\n        return cls.build(b)\n\n    @staticmethod";
    let code = CLIENT.replace("    @staticmethod", again);
    let found = urls(
        &format!("{code}\n{fixed}\n"),
        "Sub.again('http://a').fix()\nSub.again('http://a').get('/y')",
    );
    let found = found.into_iter().filter(|url| !url.ends_with("/load"));
    assert_eq!(found.collect::<Vec<_>>(), ["http://a/y", "http://fixed/x"]);

    // It is not known which `create` runs.
    let base = "class Base:\n    def __init__(self):\n        self.api = self.create()\n\n    def create(self):\n        return C('http://a')\n\n    def run(self):\n        self.api.get('/x')\n        self.create().get('/x')\n\nclass Sub(Base):\n    def create(self):\n        return C('http://b')";
    let found = urls(&format!("{CLIENT}\n{base}\n"), "Sub().run()");
    assert!(
        found
            .iter()
            .any(|url| url == "http://b/x" || url.starts_with("{self")),
        "{found:?}"
    );

    // A call on one of two classes.
    let two = "class A(C):\n    pass\n\nclass B(C):\n    pass\n\ndef pick(x):\n    if x:\n        return A('http://1')\n    return B('http://2')";
    let found = urls(
        &format!("{CLIENT}\n{two}\n"),
        "c = pick(n).build('http://a')\nc.get('/x')",
    );
    assert!(found.contains(&"http://a/x".to_string()), "{found:?}");
    assert!(
        !found
            .iter()
            .any(|url| url.starts_with('{') && url.ends_with("/x")),
        "{found:?}"
    );
}

#[test]
fn a_topic_where_the_caller_is_no_function() {
    let edges = |code: &str| {
        let code = format!("{}\n{code}\n", SENDER.replace("<>", "pass"));
        let edges = evaluated(&[("svc/m.py", &code)]).message_edges.into_iter();
        let known = edges.filter(|edge| edge.unresolved.is_empty());
        let mut topics: Vec<_> = known.map(|edge| edge.destination).collect();
        topics.sort();
        topics
    };
    assert_eq!(
        edges("C('a').join('x', 1)\nC('b').join('y', 1)"),
        ["ax", "by"]
    );
    // The variable of the class is not that of the object.
    let sub = "class Sub(C):\n    topic = 'c'\n\n    def go(self, v):\n        C.join(self, 'x', v)\n\nSub('a').go(1)";
    let code = format!("C.topic = 'c'\n{sub}");
    assert_eq!(edges(sub), ["ax"], "{code}");
}
