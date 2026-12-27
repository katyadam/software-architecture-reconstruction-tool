//! Attributes set from the constructor, its defaults, `super().__init__` or the class body
//! (#200, #223).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::{pass_attr, pass_module},
};
use models::ir::evaluted::EvaluatedIR;

pub const UNKNOWN: &str = "{self.base}/items";

pub fn evaluated(files: &[(&str, &str)]) -> EvaluatedIR {
    let records = files
        .iter()
        .map(|(path, code)| dispatch_syntactic(code, path).unwrap().unwrap());
    let ir = build_project_ir(records.collect());
    let none = HashMap::new();
    let attrs = pass_attr::resolve_all(&ir, &none);
    let consts = pass_module::resolve_all(&ir, &none, &attrs);
    evaluate(&ir, &none, &attrs, &consts)
}

/// Targets and topics of `code`, where `<URL>` is a method that gets `self.base + "/items"` and
/// `<TOPIC>` one that sends to `self.base`.
pub fn found(code: &str, others: &[(&str, &str)]) -> [Vec<String>; 2] {
    let url = "    def load(self):\n        requests.get(f'{self.base}/items')\n";
    let topic = "    def send(self, v):\n        self.producer.send(self.base, v)\n";
    [url, topic].map(|method| {
        let code = format!("import requests\n\n{}", code.replace("<USE>", method));
        let mut files = vec![("svc/client.py", code.as_str())];
        files.extend(others);
        let ir = evaluated(&files);
        let urls = ir.restcalls.into_iter().map(|call| call.target_uri);
        let edges = ir.message_edges.into_iter().map(|e| e.destination);
        let mut found: Vec<_> = urls.chain(edges).collect();
        found.sort();
        found
    })
}

pub fn check(code: &str, others: &[(&str, &str)], values: &[&str]) {
    let [urls, topics] = found(code, others);
    let expected: Vec<_> = values.iter().map(|v| format!("{v}/items")).collect();
    assert_eq!(urls, expected, "{code}");
    assert_eq!(topics, values, "{code}");
}

pub const CLASS: &str =
    "class C:\n    def __init__(self, base):\n        self.base = base\n\n<USE>";

#[test]
fn arguments_of_the_constructor() {
    for (call, expected) in [
        ("C('a')", &["a"] as &[_]),
        ("C(base='a')", &["a"]),
        ("A = 'a'\nC(A)", &["a"]),
        ("def make():\n    name = 'a'\n    return C(name)", &["a"]),
        ("C('a')\nC('b')", &["a", "b"]),
        ("class D(C):\n    pass\n\nD('a')", &["a"]),
        (
            "class X:\n    def __init__(self):\n        self.a = 'a'\n\n    def c(self):\n        return C(self.a)",
            &["a"],
        ),
    ] {
        check(&format!("{CLASS}\n{call}\n"), &[], expected);
    }
    let caller = [(
        "svc/run.py",
        "from client import C as Client\n\nClient('a')\n",
    )];
    check(CLASS, &caller, &["a"]);
    let test = [("svc/tests/test_c.py", "from client import C\n\nC('b')\n")];
    check(&format!("{CLASS}\nC('a')\n"), &test, &["a"]);
}

#[test]
fn defaults_of_the_constructor() {
    let class = CLASS.replace("base)", "base='a')");
    check(&class, &[], &["a"]);
    check(&format!("{class}\nC()\n"), &[], &["a"]);
    check(&format!("{class}\nC('b')\n"), &[], &["b"]);
    check(&format!("{class}\nC('b')\nC()\n"), &[], &["a", "b"]);
}

#[test]
fn constructors_of_base_classes() {
    for subclass in [
        "class D(C):\n    def __init__(self):\n        super().__init__('a')\n",
        "class D(C):\n    def __init__(self):\n        C.__init__(self, base='a')\n",
        "class D(C):\n    def __init__(self, url='a'):\n        super().__init__(url)\n\nD()\n",
        "class D(C):\n    def __init__(self):\n        self.base = 'b'\n        super().__init__('a')\n",
        "class D(C):\n    def __init__(self):\n        super().__init__('b')\n        self.base = 'a'\n",
        "class D(C):\n    def __init__(self, x):\n        with x:\n            self.base = 'b'\n            super().__init__('a')\n",
        "class X(C):\n    def __init__(self, base):\n        super().__init__(base)\n\nclass D(X):\n    def __init__(self):\n        super().__init__('a')\n",
    ] {
        check(&format!("{CLASS}\n{subclass}"), &[], &["a"]);
    }
    let branches = "class D(C):\n    def __init__(self, x):\n        if x:\n            super().__init__('a')\n        else:\n            super().__init__('b')\n";
    let [mut urls, topics] = found(&format!("{CLASS}\n{branches}"), &[]);
    urls.sort();
    assert_eq!(urls, ["a/items", "b/items"]);
    assert_eq!(topics, ["a", "b"]);
    // A subclass in a test is no object of the running system.
    let class = CLASS.replace("base)", "base='a')");
    let fake = "from client import C\n\nclass F(C):\n    def __init__(self):\n        super().__init__('b')\n";
    check(&class, &[("svc/tests/test_c.py", fake)], &["a"]);
}

#[test]
fn variables_of_the_class_body() {
    for code in [
        "class C:\n    base = 'a'\n\n<USE>",
        "class A:\n    base = 'b'\n\nclass C:\n    base = 'a'\n\n<USE>",
        "class A:\n    base = 'a'\n\nclass C(A):\n<USE>",
        "class C:\n    base = None\n\n<USE>\nclass D(C):\n    base = 'a'\n",
        "class C:\n    base = 'b'\n\n    def __init__(self, base):\n        self.base = base\n\n<USE>\nC('a')\n",
    ] {
        check(code, &[], &["a"]);
    }
    let conf = [("svc/conf.py", "class Conf:\n    base = 'http://a'\n")];
    let code = "import requests\nfrom conf import Conf\n\ndef load():\n    requests.get(Conf.base + '/items')\n";
    let ir = evaluated(&[("svc/m.py", code), conf[0]]);
    assert_eq!(ir.restcalls[0].target_uri, "http://a/items");
}

/// Values of two objects are not combined.
#[test]
fn base_and_path_of_one_call_belong_together() {
    let code = "import requests\n\nclass C:\n    def __init__(self, base, path):\n        self.base = base\n        self.path = path\n\n    def load(self):\n        requests.get(self.base + self.path)\n\nC('http://a', '/x')\nC('http://b', '/y')\n";
    let ir = evaluated(&[("svc/m.py", code)]);
    let urls: Vec<_> = ir.restcalls.iter().map(|c| c.target_uri.as_str()).collect();
    assert_eq!(urls, ["http://a/x", "http://b/y"]);
}

#[test]
fn an_attribute_that_is_set_again() {
    let class = CLASS.replace("= base\n", "= 'a'\n");
    let known = format!("{class}\n    def move(self):\n        self.base = 'b'\n");
    check(&known, &[], &["a", "b"]);
    check(&known.replace("= 'b'", "+= 'b'"), &[], &["a", "ab"]);
    for change in [
        "    def move(self, base):\n        self.base = base\n",
        "    def move(self):\n        self.base, x = x, 1\n",
        "    @classmethod\n    def move(cls):\n        cls.base = 'b'\n",
        "\nc = C(1)\nc.base = 'b'\n",
    ] {
        let [urls, _] = found(&format!("{class}\n{change}"), &[]);
        assert_eq!(urls, [UNKNOWN], "{change}");
    }
}

#[test]
fn unknown_values_stay_holes() {
    for code in [
        CLASS.to_string(),
        format!("{CLASS}\nC(*args)\n"),
        format!("{CLASS}\nC(read())\n"),
        format!("{CLASS}\ndef make(base='b'):\n    return C(base)\n\nmake(read())\n"),
        format!("class A:\n    base = 'b'\n\n{CLASS}"),
        "class C(Library):\n    base = 'b'\n\n<USE>\nC('a')\n".to_string(),
        "class C:\n    @property\n    def base(self):\n        return read()\n\n<USE>".to_string(),
    ] {
        let [urls, _] = found(&code, &[]);
        assert_eq!(urls, [UNKNOWN], "{code}");
    }
    // A name of the constructor is none of the method.
    let code =
        "class C:\n    def __init__(self, item):\n        self.base = f'http://a/{item}'\n\n<USE>";
    let [urls, _] = found(code, &[]);
    assert_eq!(urls, ["http://a/{__init__().item}/items"]);
}

#[test]
fn helpers_and_nested_functions_see_the_object() {
    let init =
        "import requests\n\nclass C:\n    def __init__(self, base):\n        self.base = base\n";
    for method in [
        "    def url(self, path):\n        return self.base + path\n\n    def load(self):\n        requests.get(self.url('/items'))\n",
        "    def load(self):\n        url = self.base + '/items'\n        def go():\n            requests.get(url)\n        go()\n",
        "    def load(self):\n        def go():\n            requests.get(self.base + '/items')\n        go()\n",
    ] {
        let code = format!("{init}\n{method}\nC('http://a')\n");
        let ir = evaluated(&[("svc/m.py", &code)]);
        let urls: Vec<_> = ir.restcalls.iter().map(|c| c.target_uri.as_str()).collect();
        assert_eq!(urls, ["http://a/items"], "{method}");
    }
}

/// Another object can have the setting that the name reads like: that edge stays, marked.
#[test]
fn a_setting_without_a_value_stays_unresolved() {
    let conf = [(
        "svc/conf.py",
        "import os\n\nBASE = os.environ.get('BASE')\n",
    )];
    let code = format!("import requests\n\n{}\nC('a')\n", CLASS).replace(
        "<USE>",
        "    def send(self, v):\n        self.producer.send(self.base, v)\n",
    );
    let edges = evaluated(&[("svc/client.py", &code), conf[0]]).message_edges;
    let found: Vec<_> = edges
        .iter()
        .map(|e| (e.destination.as_str(), e.unresolved.is_empty()))
        .collect();
    assert_eq!(found, [("a", true), ("os.environ.get('BASE')", false)]);
}

/// The default stays possible for a parameter that is a topic itself.
#[test]
fn a_topic_in_the_constructor() {
    for (topic, expected) in [("topic", &["a", "b"] as &[_]), ("self.topic", &["b"])] {
        let code = format!(
            "class C:\n    def __init__(self, topic='a'):\n        self.topic = topic\n        self.consumer = KafkaConsumer({topic})\n\nC('b')\n"
        );
        let edges = evaluated(&[("svc/m.py", &code)]).message_edges;
        let mut found: Vec<_> = edges.iter().map(|e| e.destination.as_str()).collect();
        found.sort();
        assert_eq!(found, expected, "{topic}");
    }
}

#[test]
fn a_text_has_the_values_of_its_time() {
    let init = "class C:\n    def __init__(self, base):\n        path = '/a'\n        base = f'{base}{path}'\n        self.base = base\n        path = '/b'\n\n<USE>\nC('http://a')\n";
    let [urls, _] = found(init, &[]);
    assert_eq!(urls, ["http://a/a/items"]);
}

#[test]
fn constants_of_the_user_count_more() {
    let code = "import requests\n\nclass Conf:\n    base = 'http://b'\n\ndef load():\n    requests.get(Conf.base + '/items')\n";
    let record = dispatch_syntactic(code, "svc/m.py").unwrap().unwrap();
    let ir = build_project_ir(vec![record]);
    let given = HashMap::from([("Conf.base".to_string(), "http://a".to_string())]);
    let calls = evaluate(&ir, &given, &HashMap::new(), &Default::default()).restcalls;
    assert_eq!(calls[0].target_uri, "http://a/items");
    // Also of an object that another file has by another name.
    let config = "class Conf:\n    base = 'http://b'\n\nconf = Conf()\n";
    let code = "import requests\nfrom config import conf as c\n\ndef load():\n    requests.get(c.base + '/items')\n";
    let files = [("svc/m.py", code), ("svc/config.py", config)];
    let records = files.map(|(path, code)| dispatch_syntactic(code, path).unwrap().unwrap());
    let ir = build_project_ir(records.into());
    let given = HashMap::from([("conf.base".to_string(), "http://a".to_string())]);
    let calls = evaluate(&ir, &given, &HashMap::new(), &Default::default()).restcalls;
    assert_eq!(calls[0].target_uri, "http://a/items");
}

/// Exchange and key of an edge that also reads a local, and an edge that reads no attribute.
#[test]
fn no_edge_with_half_of_its_values() {
    let code = "AUDIT_TOPIC = 'audit'\nchannel = pika.BlockingConnection().channel()\n\nclass C:\n    name = 'svc'\n\n    def __init__(self, exchange):\n        self.exchange = exchange\n\n    def send(self, m):\n        key = 'k'\n        channel.basic_publish(exchange=self.exchange, routing_key=key, body=m)\n\nC('ex')\n";
    let edges = evaluated(&[("svc/m.py", code)]).message_edges;
    let found: Vec<_> = edges.iter().map(|e| e.destination.as_str()).collect();
    assert_eq!(found, ["ex:k"]);
    let code = "AUDIT_TOPIC = 'audit'\nproducer = KafkaProducer()\n\nclass Conf:\n    name = 'svc'\n\ndef send(v, topic='orders'):\n    producer.send(topic, v)\n";
    let edges = evaluated(&[("svc/m.py", code)]).message_edges;
    let found: Vec<_> = edges.iter().map(|e| e.destination.as_str()).collect();
    assert_eq!(found, ["orders"]);
}

/// Code that can change an attribute without a plain assignment in a method of its own.
#[test]
fn hidden_changes_leave_a_hole() {
    let class = CLASS.replace("= base\n", "= 'a'\n");
    let of_class = "class C:\n    base = 'b'\n\n<INIT>\n<USE>";
    let moved = format!("{class}\n    def move(self, base):\n        self.base = base\n");
    for code in [
        // The override runs the method that it overrides.
        format!("{moved}\nclass D(C):\n    def move(self, base):\n        super().move(base)\n\nD('x')\n"),
        // Which `base` the property sets is not known.
        format!("{class}\n    @property\n    def url(self):\n        return 1\n\n    @url.setter\n    def url(self, v):\n        self.base = v\n\nC('x')\n"),
        of_class.replace("<INIT>", "    def __init__(self, **options):\n        for k, v in options.items():\n            setattr(self, k, v)\n") + "\nC(base='a')\n",
        of_class.replace("<INIT>", "    def __init__(self, v):\n        setattr(self, 'base', v)\n") + "\nC('a')\n",
        of_class.replace("<INIT>", "    def __init__(self, **options):\n        self.__dict__.update(options)\n") + "\nC(base='a')\n",
        // A constructor that is not known.
        of_class.replace("class C:", "class C(Library):").replace("<INIT>", "    def __init__(self):\n        super().__init__('a')\n"),
        "class B:\n    base = 'b'\n\n    def __init__(self):\n        self.base = 'a'\n\n<USE>\nclass C(Library, B):\n    pass\n\nC()\n".to_string(),
        // The default of the function around it.
        format!("{CLASS}\ndef make(base='b'):\n    def build():\n        return C(base)\n    return build\n\nmake('a')\n"),
    ] {
        let [urls, _] = found(&code, &[]);
        assert_eq!(urls, [UNKNOWN], "{code}");
    }
    // A thread does not change the topic.
    let thread = "class C(Thread):\n    base = 'a'\n\n    def __init__(self):\n        super().__init__(daemon=True)\n\n<USE>";
    check(thread, &[], &["a"]);
}

#[test]
fn values_at_the_time_of_the_call() {
    let code = "class X:\n    def __init__(self, base):\n        self.base = base\n";
    let code = format!("{CLASS}\n{code}\nurl = 'a'\nc = C(url)\nurl = 'b'\nx = X(url)\n");
    check(&code, &[], &["a"]);
    // One method decides what another one does.
    let code = "class C:\n    def __init__(self):\n        self.ready = False\n        self.base = 'a'\n\n    def start(self):\n        self.ready = True\n\n    def move(self):\n        if self.ready:\n            self.base = 'b'\n\n<USE>";
    check(code, &[], &["a", "b"]);
    // The subclass gets what the factory passes.
    let class = CLASS.replace("base)", "base='b')");
    let code = format!(
        "{class}\n    @classmethod\n    def of(cls):\n        return cls('a')\n\nclass D(C):\n    pass\n\nD.of()\n"
    );
    check(&code, &[], &["a"]);
}

/// The helper means its own class, not that of the caller.
#[test]
fn a_class_of_the_same_name_in_the_file_of_a_helper() {
    let urls =
        "class Conf:\n    base = 'http://a'\n\ndef items():\n    return f'{Conf.base}/items'\n";
    let code = "import requests\nfrom urls import items\n\nclass Conf:\n    base = 'http://b'\n\ndef load():\n    requests.get(items())\n";
    let calls = evaluated(&[("svc/m.py", code), ("svc/urls.py", urls)]).restcalls;
    assert!(
        !calls[0].target_uri.contains("http://b"),
        "{}",
        calls[0].target_uri
    );
}
