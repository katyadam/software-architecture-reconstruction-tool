//! Attributes of other objects (#294); `or` defaults, tuples and `None` (#295).

use super::python_attributes::{CLASS, UNKNOWN, check, evaluated, found};

pub const CONF: &str = "class Conf:\n    def __init__(self, base, path=None):\n        self.base = base\n        self.path = path\n";

/// Targets and topics of `code`, where `<USE:x>` gets `x + "/items"` or sends to `x`.
pub fn used(code: &str, others: &[(&str, &str)]) -> [Vec<String>; 2] {
    let (before, rest) = code.split_once("<USE:").unwrap();
    let (name, after) = rest.split_once('>').unwrap();
    let url = format!("requests.get({name} + '/items')");
    let topic = format!("producer.send({name}, v)");
    [url, topic].map(|call| {
        let code = format!("import requests\nproducer = KafkaProducer()\n\n{before}{call}{after}");
        let mut files = vec![("svc/m.py", code.as_str())];
        files.extend(others);
        let ir = evaluated(&files);
        let urls = ir.restcalls.into_iter().map(|call| call.target_uri);
        let edges = ir.message_edges.into_iter().map(|e| e.destination);
        urls.chain(edges).collect()
    })
}

pub fn is_known(code: &str, others: &[(&str, &str)]) {
    let [urls, topics] = used(code, others);
    assert_eq!(urls, ["a/items"], "{code}");
    assert_eq!(topics, ["a"], "{code}");
}

pub fn is_unknown(code: &str, others: &[(&str, &str)]) {
    let [urls, topics] = used(code, others);
    let is_guess = |text: &String| text.starts_with('a') || text.starts_with('b');
    assert!(!urls.iter().any(is_guess), "{urls:?}\n{code}");
    assert!(!topics.iter().any(is_guess), "{topics:?}\n{code}");
}

#[test]
fn an_object_in_a_variable() {
    for code in [
        "conf = Conf('a')\nother = Conf('b')\n\ndef go(v):\n    <USE:conf.base>\n",
        "def go(v):\n    other = Conf('b')\n    conf = Conf(base='a')\n    <USE:conf.base>\n",
        "def go(v):\n    conf = Conf('a')\n    url = conf.base\n    <USE:url>\n",
        "conf = Conf('b')\n\ndef go(v):\n    conf = Conf('a')\n    <USE:conf.base>\n",
        "def go(v):\n    conf = Conf('a')\n    def run():\n        <USE:conf.base>\n    run()\n",
        "def go(v):\n    first = Conf('a')\n    conf = Conf(first.base)\n    <USE:conf.base>\n",
        "def go(v):\n    conf = None\n    conf = Conf('a')\n    <USE:conf.base>\n",
    ] {
        is_known(&format!("{CONF}\n{code}"), &[]);
    }
}

#[test]
fn an_object_of_another_module() {
    let config = format!("{CONF}\nconf = Conf('a')\n");
    let config = [("svc/config.py", config.as_str())];
    for (import, name) in [
        ("from config import conf", "conf"),
        ("from config import conf as c", "c"),
        ("import config", "config.conf"),
    ] {
        is_known(
            &format!("{import}\n\ndef go(v):\n    <USE:{name}.base>\n"),
            &config,
        );
    }
    let settings = [(
        "svc/config.py",
        "class Settings(BaseSettings):\n    base: str = 'a'\n    other: str = 'b'\n\nsettings = Settings()\n",
    )];
    is_known(
        "from config import settings\n\ndef go(v):\n    <USE:settings.base>\n",
        &settings,
    );
}

#[test]
fn an_object_in_an_attribute() {
    let class = "class C:\n    def __init__(self, url):\n        <INIT>\n\n    def set(self):\n        <SET>\n\n    def go(self, v):\n        <USE:self.conf.base>\n\nC('a')\n";
    let class = format!("{CONF}\n{class}");
    for (init, set) in [
        ("self.conf = Conf('a')", "pass"),
        ("self.conf = Conf(url)", "pass"),
        ("self.url = url\n        self.conf = Conf(self.url)", "pass"),
        ("self.conf = None", "self.conf = Conf('a')"),
    ] {
        is_known(&class.replace("<INIT>", init).replace("<SET>", set), &[]);
    }
    for (init, set) in [
        ("self.conf = Conf('a')", "self.conf = Conf('b')"),
        ("self.conf = Conf('a')", "self.conf = read()"),
        ("self.conf = Conf('a')", "self.conf.base = read()"),
        ("self.conf = Conf(read())", "pass"),
    ] {
        is_unknown(&class.replace("<INIT>", init).replace("<SET>", set), &[]);
    }
    // The constructor reads it.
    for init in [
        "conf = Conf('a')\n        self.base = conf.base",
        "self.conf = Conf('a')\n        self.base = self.conf.base",
        "self.base = module.base",
    ] {
        let class = CLASS.replace("self.base = base", init);
        check(
            &format!("{CONF}\nmodule = Conf('a')\n\n{class}\nC('b')\n"),
            &[],
            &["a"],
        );
    }
}

/// Host and port of one object belong together, also if its class has other objects.
#[test]
fn values_of_two_objects_are_not_mixed() {
    let code = format!(
        "import requests\n\n{CONF}\na = Conf('http://a', '/x')\nb = Conf('http://b', '/y')\n\ndef go():\n    requests.get(a.base + a.path)\n\nclass C:\n    def __init__(self, base, path):\n        self.conf = Conf(base, path)\n\n    def load(self):\n        requests.get(self.conf.base + self.conf.path)\n\nC('http://c', '/x')\nC('http://d', '/y')\n"
    );
    let mut urls: Vec<_> = evaluated(&[("svc/m.py", &code)])
        .restcalls
        .into_iter()
        .map(|call| call.target_uri)
        .collect();
    urls.sort();
    assert_eq!(urls, ["http://a/x", "http://c/x", "http://d/y"]);
}

#[test]
fn an_object_that_can_be_another_one() {
    let module = format!("{CONF}\nconf = Conf('a')\n");
    for code in [
        "def go(v, conf):\n    <USE:conf.base>\n",
        "conf.base = read()\n\ndef go(v):\n    <USE:conf.base>\n",
        "def init():\n    global conf\n    conf = Conf(read())\n\ndef go(v):\n    <USE:conf.base>\n",
        "conf = read()\n\ndef go(v):\n    <USE:conf.base>\n",
        "def go(v, conf=None):\n    if conf is None:\n        conf = Conf('b')\n    <USE:conf.base>\n",
        "def go(v):\n    conf = Conf('a')\n    if v:\n        conf = Conf(read())\n    <USE:conf.base>\n",
        "def go(v):\n    conf = Conf('a')\n    def f():\n        nonlocal conf\n        conf = read()\n    f()\n    <USE:conf.base>\n",
        "def go(v):\n    from other import conf\n    <USE:conf.base>\n",
        "def go(v):\n    conf = lib.session().Conf('a')\n    <USE:conf.base>\n",
        "for x in read():\n    conf = Conf('b')\n\ndef go(v):\n    <USE:conf.base>\n",
        "while read():\n    if x:\n        conf = read()\n\ndef go(v):\n    <USE:conf.base>\n",
        "if (conf := read()):\n    pass\n\ndef go(v):\n    <USE:conf.base>\n",
        "for k, v in read():\n    setattr(conf, k, v)\n\ndef go(v):\n    <USE:conf.base>\n",
        "conf.__dict__.update(read())\n\ndef go(v):\n    <USE:conf.base>\n",
        "vars(conf).update(read())\n\ndef go(v):\n    <USE:conf.base>\n",
        "for k, v in read():\n    conf.__dict__[k] = v\n\ndef go(v):\n    <USE:conf.base>\n",
        "vars(conf)['base'] = read()\n\ndef go(v):\n    <USE:conf.base>\n",
        "conf.__dict__ = read()\n\ndef go(v):\n    <USE:conf.base>\n",
    ] {
        is_unknown(&format!("{module}\n{code}"), &[]);
    }
    let import = "from config import conf\nimport config\n";
    let fix = [
        ("svc/config.py", module.as_str()),
        ("svc/fix.py", "def fix(c):\n    c.base = read()\n"),
    ];
    for change in [
        "conf.base = read()\n",
        "config.conf = read()\n",
        "from fix import fix\nfix(conf)\n",
        "vars(conf).update(read())\n",
        "from fix import fix\nfrom config import Conf\nconf = Conf('a')\nfix(conf)\n",
    ] {
        is_unknown(
            &format!("{import}{change}\ndef go(v):\n    <USE:conf.base>\n"),
            &fix,
        );
    }
}

/// The constructor gives the value, not the body of the class.
#[test]
fn constructors_from_fields() {
    let go = "\ndef go(v):\n    <USE:conf.base>\n";
    for class in [
        "@dataclass\nclass Conf:\n    base: str\n    port: int = 1\n\nconf = Conf('a')\n",
        "@dataclass\nclass Conf:\n    port: int = 1\n    base: str = 'b'\n\nconf = Conf(base='a')\n",
        "@dataclass\nclass Conf:\n    name: str = field(default='b', init = False)\n    base: str = 'b'\n    other: str = 'c'\n\nconf = Conf('a', 'c')\n",
        "class Conf(NamedTuple):\n    name: str\n    base: str\n\nconf = Conf('b', 'a')\n",
        "@dataclass\nclass Conf:\n    base: str\n\n    def __post_init__(self):\n        self.base = 'a' + self.base\n\nconf = Conf('')\n",
        "DEFAULT = 'a'\n\n@dataclass\nclass Conf:\n    name: str\n    base: str = DEFAULT\n\nconf = Conf('b')\n",
        "class Conf:\n    base = 'b'\n    def __init__(self, base):\n        self.base = base\n\nconf = Conf('a')\n",
    ] {
        is_known(&format!("{class}{go}"), &[]);
    }
    for class in [
        "@dataclass\nclass Conf:\n    base: str\n\nconf = Conf(read())\n",
        "class Conf:\n    base: str\n    @overload\n    def __init__(self, base): ...\n    @overload\n    def __init__(self): ...\n    def __init__(self, base):\n        self.base = read(base)\n\nconf = Conf('a')\n",
        "class Conf:\n    base: str\n    if PY3:\n        def __init__(self, base):\n            self.base = read(base)\n\nconf = Conf('a')\n",
        "class Conf(BaseModel):\n    base: str\n\n    @validator('base')\n    def b(cls, v):\n        return read(v)\n\nconf = Conf(base='a')\n",
        "@dataclass(frozen=True)\nclass Conf:\n    base: str\n\n    def __post_init__(self):\n        object.__setattr__(self, 'base', read(self.base))\n\nconf = Conf('a')\n",
        "@dataclass(frozen=True)\nclass Conf:\n    base: str\n\n    def __post_init__(self):\n        super().__setattr__('base', read(self.base))\n\nconf = Conf('a')\n",
        "class Conf(Library):\n    name: str\n    base: str\n\nconf = Conf('b', 'a')\n",
    ] {
        is_unknown(&format!("{class}{go}"), &[]);
    }
}

#[test]
fn or_in_the_constructor() {
    let class = |value: &str, call: &str| {
        let class = CLASS.replace("base)", "base=None)");
        let class = class.replace("self.base = base", &format!("self.base = {value}"));
        format!("import os\nA = 'a'\n{class}\n{call}\n")
    };
    for (value, call) in [
        ("base or 'a'", "C()"),
        ("base or 'a'", "C(None)"),
        ("base or 'a'", "C('')"),
        ("base or 'a'", ""),
        ("base or 'b'", "C('a')"),
        ("base or A", "C()"),
        ("base or None or ('' or 'a')", "C()"),
        ("(base or 'a')", "C()"),
    ] {
        check(&class(value, call), &[], &["a"]);
    }
    check(&class("base or 'a'", "C()\nC('b')"), &[], &["a", "b"]);
    // What the caller passes stays possible: the target keeps its hole. The topic has the default.
    let [urls, topics] = found(&class("base or 'a'", "C(read())"), &[]);
    assert_eq!(urls, [UNKNOWN]);
    assert_eq!(topics, ["a"]);
    for value in ["base and 'a'", "read() or base", "None"] {
        let [urls, _] = found(&class(value, "C()"), &[]);
        assert_eq!(urls, [UNKNOWN], "{value}");
    }
}

#[test]
fn or_of_variables_and_constants() {
    for code in [
        "def go(v, base=None):\n    url = base or 'a'\n    <USE:url>\n",
        "def go(v, base):\n    base = base or 'a'\n    <USE:base>\n",
        "def go(v):\n    base = 'a'\n    url = base or 'b'\n    <USE:url>\n",
        "def go(v, base=0):\n    url = base or 'a'\n    <USE:url>\n",
        "A = 'a'\nBASE = A or 'b'\n\ndef go(v):\n    <USE:BASE>\n",
        "BASE = read() or 'a'\n\ndef go(v):\n    <USE:BASE>\n",
    ] {
        is_known(code, &[]);
    }
    let config = [("svc/config.py", "BASE = read() or 'a'\n")];
    is_known(
        "from config import BASE\n\ndef go(v):\n    <USE:BASE>\n",
        &config,
    );
}

#[test]
fn attributes_in_a_tuple() {
    for init in [
        "self.base, self.n = base, 1",
        "n, self.base = 1, base",
        "(self.n, self.base) = (1, base)",
        "self.n, self.other = base, 'b'\n        self.base, self.other = self.n, self.base",
    ] {
        let class = CLASS.replace("self.base = base", init);
        check(&format!("{class}\nC('a')\n"), &[], &["a"]);
    }
    for init in [
        "self.base, self.n = read()",
        "self.base, *self.n = base, 1",
        "self.base, self.n = self.n, base",
        "self.base, other.x = base, 1",
    ] {
        let class = CLASS.replace("self.base = base", init);
        let [urls, _] = found(&format!("{class}\nC('a')\n"), &[]);
        assert_eq!(urls, [UNKNOWN], "{init}");
    }
}

#[test]
fn none_hides_no_value() {
    for code in [
        "class C:\n    def __init__(self):\n        self.base = None\n\n    def connect(self):\n        self.base = 'a'\n\n<USE>",
        "class C:\n    def __init__(self):\n        self.base = 'a'\n\n    def close(self):\n        self.base = None\n\n<USE>",
        "class C:\n    base = None\n\n    def connect(self):\n        self.base = 'a'\n\n<USE>",
        "class C:\n    def __init__(self, n):\n        self.base = None\n        if n:\n            self.base = 'a'\n\n<USE>",
    ] {
        check(code, &[], &["a"]);
    }
    is_known(
        "def go(v, n):\n    base = None\n    if n:\n        base = 'a'\n    <USE:base>\n",
        &[],
    );
    let unknown = "class C:\n    def __init__(self):\n        self.base = None\n\n    def connect(self, base):\n        self.base = base\n\n<USE>";
    let [urls, _] = found(unknown, &[]);
    assert_eq!(urls, [UNKNOWN]);
}

/// A side that is not read can have any value, also one written there.
#[test]
fn or_with_sides_that_are_not_read() {
    for value in ["v and 'c' or 'a'", "('c' if v else 'd') or 'a'"] {
        is_unknown(
            &format!("def go(v):\n    url = {value}\n    <USE:url>\n"),
            &[],
        );
    }
    for value in [
        "flag or False",
        "read() or flag or True",
        "None or False",
        "'' or True",
    ] {
        let code = format!(
            "import requests\n\ndef go(flag):\n    flag = {value}\n    if flag:\n        url = 'http://a'\n    else:\n        url = 'http://b'\n    requests.get(url)\n"
        );
        let ir = evaluated(&[("svc/m.py", &code)]);
        assert_eq!(ir.restcalls.len(), 2, "{value}");
    }
}

/// A method and a function that make or change the object get anything, not only the default.
#[test]
fn or_of_what_a_function_gets() {
    let factory = format!("{}\ndef make(u=None):\n    return C(u or 'a')\n", CLASS);
    let method = "class C:\n    def connect(self, u):\n        self.base = u or 'a'\n\n<USE>";
    for code in [factory.as_str(), method] {
        let [urls, _] = found(code, &[]);
        assert!(urls.contains(&UNKNOWN.to_string()), "{urls:?}\n{code}");
    }
}

/// Which file comes first does not matter, also if modules import each other.
#[test]
fn modules_that_import_each_other() {
    let m = format!("import requests\nfrom n import nc\n\n{CONF}\nconf = Conf('http://a')\n");
    let go = |name: &str| format!("\ndef go():\n    requests.get({name}.base)\n");
    let m = m + &go("conf");
    let n = "from m import conf, Conf\nnc = Conf(conf.base)\n";
    let z = format!("import requests\nfrom n import nc\n{}", go("nc"));
    let a = format!("import requests\nfrom m import conf\n{}", go("conf"));
    let mut files = [
        ("svc/a.py", a.as_str()),
        ("svc/m.py", &m),
        ("svc/n.py", n),
        ("svc/z.py", &z),
    ];
    for _ in 0..files.len() {
        files.rotate_left(1);
        let ir = evaluated(&files);
        let urls: Vec<_> = ir.restcalls.iter().map(|c| c.target_uri.as_str()).collect();
        assert_eq!(urls, ["http://a"; 3], "{:?}", files[0].0);
    }
}

/// The deployment can set another value than the default.
#[test]
fn a_flag_of_the_settings_decides_no_branch() {
    let settings = "class Settings(BaseSettings):\n    \"\"\"Doc\"\"\"\n\n    # API\n    a: int = 1\n\n    flag: bool = False\n\nsettings = Settings()\n";
    let code = "import requests\nfrom config import settings\n\ndef go():\n    if settings.flag:\n        url = 'http://a'\n    else:\n        url = 'http://b'\n    requests.get(url)\n";
    let ir = evaluated(&[("svc/m.py", code), ("svc/config.py", settings)]);
    let urls: Vec<_> = ir.restcalls.iter().map(|c| c.target_uri.as_str()).collect();
    assert_eq!(urls, ["http://a", "http://b"]);
}

#[test]
fn imports_of_two_objects_by_one_name() {
    let dev = format!("{CONF}\nconf = Conf('a')\n");
    let prod = format!("{CONF}\nconf = Conf('b')\n");
    let others = [("svc/dev.py", dev.as_str()), ("svc/prod.py", prod.as_str())];
    let code = "def f():\n    from dev import conf\n\ndef go(v):\n    from prod import conf\n    <USE:conf.base>\n";
    is_unknown(code, &others);
}

/// A helper that starts with `None` returns only the text.
#[test]
fn none_is_no_part_of_a_text() {
    let code = "import requests\n\ndef url(n):\n    base = None\n    if n:\n        base = 'http://a'\n    return base + '/items'\n\ndef go(n):\n    requests.get(url(n))\n";
    let ir = evaluated(&[("svc/m.py", code)]);
    let urls: Vec<_> = ir.restcalls.iter().map(|c| c.target_uri.as_str()).collect();
    assert_eq!(urls, ["http://a/items"]);
}
