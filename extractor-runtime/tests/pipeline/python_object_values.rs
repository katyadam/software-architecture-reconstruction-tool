//! Objects that are made in another place than used, and defaults that are no text (#303, #304).

use super::{
    python_attribute_forms::{CONF, is_known, is_unknown, used},
    python_attributes::{CLASS, UNKNOWN, check, evaluated, found},
};

const CLIENT: &str = "class C:\n    def __init__(self, conf=None):\n        self.conf = conf\n\n    def go(self, v):\n        <USE:self.conf.base>\n";
const NESTED: &str = "class Outer:\n    def __init__(self, api):\n        self.api = api\n";

#[test]
fn an_object_as_an_argument_of_a_constructor() {
    for call in [
        "C(Conf('a'))",
        "C(conf=Conf(base='a'))",
        "settings = Conf('a')\nC(settings)",
        "def make():\n    conf = Conf('a')\n    return C(conf)",
        "def make():\n    conf = Conf('a')\n    other = conf\n    return C(other)",
        "class A:\n    def __init__(self, conf):\n        self.c = C(conf)\n\nA(Conf('a'))",
        "class D(C):\n    def __init__(self, conf):\n        super().__init__(conf)\n\nD(Conf('a'))",
        "C(Outer(Conf('a')).api)\nC(Conf('a'))",
    ] {
        let code = format!("{CONF}\n{NESTED}\n{CLIENT}\n{call}\n");
        if call.contains("Outer") {
            // The object of a new object is not read.
            let [urls, _] = used(&code, &[]);
            assert!(urls.contains(&"a/items".to_string()), "{urls:?}");
            continue;
        }
        is_known(&code, &[]);
    }
    let settings = format!("{CONF}\nsettings = Conf('a')\n");
    is_known(
        &format!("from config import settings\n\n{CLIENT}\nC(settings)\n"),
        &[("svc/config.py", settings.as_str())],
    );
    let nested = CLIENT.replace("conf.base", "conf.api.base");
    is_known(
        &format!("{CONF}\n{NESTED}\n{nested}\nC(Outer(Conf('a')))\n"),
        &[],
    );
    is_known(
        &format!("{CONF}\n{NESTED}\n{CLIENT}\nouter = Outer(Conf('a'))\nC(outer.api)\n"),
        &[],
    );
}

#[test]
fn an_object_or_a_default_one() {
    let class = CLIENT.replace("= conf\n", "= conf or Conf('a')\n");
    is_known(&format!("{CONF}\n{class}\nC()\n"), &[]);
    let class = CLIENT.replace("= conf\n", "= conf if conf else Conf('b')\n");
    is_known(&format!("{CONF}\n{class}\nC(Conf('a'))\n"), &[]);
    is_unknown(&format!("{CONF}\n{class}\nC(read())\n"), &[]);
}

#[test]
fn an_object_that_is_not_known() {
    let conf = CONF.replace("base,", "base='b',");
    for call in [
        "C(Conf(read()))",
        "C(Conf(*read()))",
        "C(read())",
        "C(None)",
        "def make(conf):\n    return C(conf)\n\nconf = Conf('b')",
        "def make():\n    conf = Conf('b')\n    conf.base = read()\n    return C(conf)",
        "conf = Conf(read())\nC(conf)",
    ] {
        is_unknown(&format!("{conf}\n{CLIENT}\n{call}\n"), &[]);
    }
    let set = "\n    def set(self, conf):\n        self.conf = conf\n";
    is_unknown(&format!("{conf}\n{CLIENT}{set}\nC(Conf('a'))\n"), &[]);
    // The default of the class is none of this object.
    for made in ["Conf(read())", "Conf(base=read())", "Conf(*read())"] {
        let go = "def go(v):\n    <USE:conf.base>\n";
        is_unknown(&format!("{conf}\nconf = {made}\n\n{go}"), &[]);
        let model = "class Conf(BaseSettings):\n    base: str = 'b'\n";
        is_unknown(&format!("{model}\nconf = {made}\n\n{go}"), &[]);
    }
}

#[test]
fn objects_of_two_callers() {
    let code = format!("{CONF}\n{CLIENT}\nC(Conf('a'))\nC(Conf('b'))\n");
    let [urls, topics] = used(&code, &[]);
    assert_eq!(urls, ["a/items", "b/items"]);
    assert_eq!(topics, ["a", "b"]);
}

/// Targets of `load(conf)`, called by `call`.
fn passed(load: &str, call: &str) -> Vec<String> {
    let code = format!(
        "import requests\n\n{CONF}\n{NESTED}\ndef load(conf, path='/x'):\n    {load}\n\n{call}\n"
    );
    let calls = evaluated(&[("svc/m.py", &code)]).restcalls.into_iter();
    calls.map(|call| call.target_uri).collect()
}

#[test]
fn an_object_as_a_parameter_of_a_function() {
    let load = "requests.get(conf.base + '/items')";
    for call in [
        "if __name__ == '__main__':\n    load(Conf('http://a'))",
        "def go():\n    load(Conf('http://a'))",
        "def go():\n    load(conf=Conf(base='http://a'))",
        "def go():\n    c = Conf('http://a')\n    load(c)",
        "c = Conf('http://a')\n\ndef go():\n    load(c)",
        "def outer(c):\n    load(c)\n\ndef go():\n    outer(Conf('http://a'))",
        "class C:\n    def __init__(self):\n        self.c = Conf('http://a')\n\n    def go(self):\n        load(self.c)",
        "def go():\n    o = Outer(Conf('http://a'))\n    load(o.api)",
    ] {
        assert_eq!(passed(load, call), ["http://a/items"], "{call}");
    }
    let go = "def go():\n    load(Conf('http://a'), '/items')";
    for load in [
        "requests.get(f'{conf.base}/items')",
        "url = conf.base + '/items'\n    requests.get(url)",
        "requests.get(conf.base + path)",
    ] {
        assert_eq!(passed(load, go), ["http://a/items"], "{load}");
    }
    let two = "def go():\n    load(Conf('http://a'))\n    load(Conf('http://b'))";
    assert_eq!(passed(load, two), ["http://a/items", "http://b/items"]);
    let unknown = "def go():\n    load(Conf(read()))";
    assert_eq!(passed(load, unknown), ["{conf.base}/items"]);
    let one = "def go():\n    load(Conf('http://a'))\n    load(Conf(read()))";
    assert_eq!(passed(load, one), ["http://a/items", "{conf.base}/items"]);
}

#[test]
fn an_object_in_the_body_of_a_class() {
    let class =
        "class C:\n    conf = <MAKE>\n\n    def go(self, v):\n        <USE:self.conf.base>\n";
    let class = format!("{CONF}\nmodule = Conf('a')\n\n{class}");
    for make in ["Conf('a')", "Conf(base='a')", "module"] {
        is_known(&class.replace("<MAKE>", make), &[]);
    }
    let known = class.replace("<MAKE>", "Conf('a')");
    is_known(&known.replace("USE:self", "USE:C"), &[]);
    is_known(&format!("{known}\nclass D(C):\n    pass\n"), &[]);
    let init =
        |value: &str| format!("{known}\n    def __init__(self):\n        self.conf = {value}\n");
    let other = known.replace("Conf('a')\n\n    def", "Conf('b')\n\n    def");
    is_known(
        &format!("{other}\n    def __init__(self):\n        self.conf = Conf('a')\n"),
        &[],
    );
    is_unknown(&init("read()"), &[]);
    is_unknown(&class.replace("<MAKE>", "Conf(read())"), &[]);
    for method in [
        "    def set(self, conf):\n        self.conf = conf\n",
        "    def set(self):\n        self.conf.base = read()\n",
    ] {
        is_unknown(&format!("{known}\n{method}"), &[]);
    }
}

#[test]
fn conditional_values() {
    let class = |value: &str, call: &str| {
        let class = CLASS.replace("base)", "base=None, x=None)");
        let class = class.replace("self.base = base", &format!("self.base = {value}"));
        format!("{class}\n{call}\n")
    };
    for (value, call) in [
        ("base if base else 'a'", "C()"),
        ("base if base else 'b'", "C('a')"),
        ("base if base is not None else 'a'", "C()"),
        ("'a' if base is None else base", "C()"),
        ("'b' if not base else base", "C('a')"),
        ("(base if base else 'a')", ""),
        ("'a' if x else 'a'", "C()"),
    ] {
        check(&class(value, call), &[], &["a"]);
    }
    check(&class("'a' if x else 'b'", "C()"), &[], &["a", "b"]);
    check(&class("base if x else 'b'", "C('a')"), &[], &["a", "b"]);
    for value in ["read() if x else 'b'", "base if base else 'b'"] {
        let [urls, _] = found(&class(value, "C(read())"), &[]);
        assert_eq!(urls, [UNKNOWN], "{value}");
    }
    for test in ["base is None", "not base"] {
        let set = format!("if {test}:\n            base = 'b'\n        self.base = base");
        let class = CLASS.replace("self.base = base", &set);
        check(&format!("{class}\nC('a')\n"), &[], &["a"]);
        let class = class.replace("base)", "base=None)").replace("'b'", "'a'");
        check(&format!("{class}\nC()\n"), &[], &["a"]);
        let [urls, _] = found(&format!("{class}\nC(read())\n"), &[]);
        assert_eq!(urls, [UNKNOWN], "{test}");
    }
    is_known(
        "def go(v, base=None):\n    url = base if base else 'a'\n    <USE:url>\n",
        &[],
    );
    is_unknown(
        "def go(v, base):\n    url = base if v else 'a'\n    <USE:url>\n",
        &[],
    );
}

#[test]
fn constants_made_of_an_object() {
    let conf = CONF.replace("base,", "base='b',");
    let go = "\ndef go(v):\n    <USE:URL>\n";
    for url in [
        "URL = conf.base",
        "URL = f'{conf.base}'",
        "ROOT = conf.base\nURL = ROOT",
    ] {
        let module = format!("{conf}\nconf = Conf('a')\n{url}\n");
        is_known(&format!("{module}{go}"), &[]);
        let config = [("svc/config.py", module.as_str())];
        is_known(&format!("from config import URL\n{go}"), &config);
        let of_module = go.replace("URL", "config.URL");
        is_known(&format!("import config\n{of_module}"), &config);
        is_known(&format!("from config import conf\n{url}\n{go}"), &config);
    }
    let unknown = format!("{conf}\nconf = Conf(read())\nURL = conf.base\n");
    is_unknown(&format!("{unknown}{go}"), &[]);
    let own = "\ndef go(v):\n    URL = 'a'\n    <USE:URL>\n";
    is_known(
        &format!("{conf}\nconf = Conf('b')\nURL = conf.base\n{own}"),
        &[],
    );
}

#[test]
fn defaults_of_lookups_that_are_names() {
    let go = "\ndef go(v):\n    <USE:BASE>\n";
    for lookup in [
        "os.getenv('X') or DEF",
        "os.getenv('X', DEF)",
        "os.environ.get('X') or DEF",
        "DEF if os.getenv('X') is None else os.getenv('X')",
        "os.getenv('X') if os.getenv('X') else DEF",
    ] {
        is_known(&format!("DEF = 'a'\nBASE = {lookup}\n{go}"), &[]);
        let defs = [("svc/defs.py", "DEF = 'a'\n")];
        is_known(
            &format!("from defs import DEF\nBASE = {lookup}\n{go}"),
            &defs,
        );
        let class = CLASS.replace("self.base = base", &format!("self.base = {lookup}"));
        check(&format!("DEF = 'a'\n\n{class}\nC('b')\n"), &[], &["a"]);
    }
}

#[test]
fn an_object_that_another_one_replaces() {
    let class = |value: &str| {
        let set = format!("conf = {value}\n        self.conf = conf");
        CLIENT.replace("self.conf = conf", &set)
    };
    let code = |value: &str| format!("{CONF}\n{}\nC(Conf('a'))\n", class(value));
    is_unknown(&code("conf.for_env()"), &[]);
    is_known(&code("conf or Conf('b')"), &[]);
    let set = "if conf is None:\n            conf = Conf('b')\n        self.conf = conf";
    let class = CLIENT.replace("self.conf = conf", set);
    is_known(&format!("{CONF}\n{class}\nC(Conf('a'))\n"), &[]);
    let class = CLIENT.replace("class C:\n", "class C:\n    conf = Conf('b')\n\n");
    let sub = "class D(C):\n    def __init__(self, conf):\n        super().__init__(conf)\n";
    is_unknown(&format!("{CONF}\n{class}\n{sub}\nD(read())\n"), &[]);
    let config = format!("{CONF}\nconf = Conf('b')\n");
    let code = "from config import conf\n\nconf = conf.fresh()\nURL = conf.base\n\ndef go(v):\n    <USE:URL>\n";
    let [urls, _] = used(code, &[("svc/config.py", config.as_str())]);
    assert!(!urls.contains(&"b/items".to_string()), "{urls:?}");
    let load = "c = conf or Conf('http://b')\n    requests.get(c.base + '/items')";
    let urls = passed(load, "load(Conf('http://a'))");
    assert!(!urls.contains(&"http://b/items".to_string()), "{urls:?}");
}

#[test]
fn only_none_is_replaced() {
    for test in [
        "base if base is not None else 'b'",
        "'b' if base is None else base",
    ] {
        let class = CLASS.replace("= base\n", &format!("= {test}\n"));
        let [urls, _] = found(&format!("{class}\nC('')\n"), &[]);
        assert_eq!(urls, [UNKNOWN], "{test}");
        check(&format!("{class}\nC(None)\n"), &[], &["b"]);
    }
}

#[test]
fn calls_with_the_same_object() {
    let load = "requests.get(conf.base + '/items')";
    let go = "def go():\n    url = 'http://a'\n    load(Conf(url))\n    url = 'http://b'\n    load(Conf(url))";
    assert_eq!(passed(load, go), ["http://a/items", "http://b/items"]);
    assert_eq!(passed(load, "load(Conf('http://a'))"), ["http://a/items"]);
    let go = go
        .replacen("(url))", "(url), '/1')", 1)
        .replacen("(url))", "(url), '/2')", 1);
    let urls = passed("requests.get(conf.base + path)", &go);
    assert_eq!(urls, ["http://a/1", "http://b/2"]);
}

#[test]
fn an_object_that_a_method_makes_later() {
    let class = "class C:\n    conf = None\n\n    def setup(self):\n        self.conf = Conf('a')\n\n    def go(self, v):\n        <USE:self.conf.base>\n";
    is_known(&format!("{CONF}\n{class}"), &[]);
    let body = "conf = Conf('a')\n\nclass C:\n    url = conf.base\n\n    def go(self, v):\n        <USE:self.url>\n";
    is_known(&format!("{CONF}\n{body}"), &[]);
}
