//! Which method of an object gives a value: properties, the `self` around a nested function, and
//! methods that a subclass replaces (#290, #289).

use super::python_attributes::evaluated;

const IMPORTS: &str =
    "import requests\nfrom kafka import KafkaProducer\nproducer = KafkaProducer()\n\n";

/// The known targets and topics of `code`, where `USE(x)` requests `x` or sends to it.
fn found(code: &str, others: &[(&str, &str)]) -> [Vec<String>; 2] {
    ["requests.get(", "producer.send("].map(|call| {
        let with_use = |code: &str| format!("{IMPORTS}{}", code.replace("USE(", call));
        let mut files = vec![("svc/m.py".to_string(), with_use(code))];
        files.extend(
            others
                .iter()
                .map(|(p, code)| (p.to_string(), with_use(code))),
        );
        let files: Vec<_> = files
            .iter()
            .map(|(p, c)| (p.as_str(), c.as_str()))
            .collect();
        let ir = evaluated(&files);
        let urls = ir.restcalls.into_iter().map(|call| call.target_uri);
        let edges = ir.message_edges.into_iter();
        let topics = edges
            .filter(|e| e.unresolved.is_empty())
            .map(|e| e.destination);
        let mut found: Vec<_> = urls.chain(topics).collect();
        found.sort();
        found.dedup();
        found
    })
}

fn check(code: &str, expected: &[&str]) {
    let [urls, topics] = found(code, &[]);
    assert_eq!(urls, expected, "{code}");
    assert_eq!(topics, expected, "{code}");
}

const LOAD: &str = "    def load(self):\n        USE(self.url)\n";

#[test]
fn a_property_has_the_value_that_its_method_returns() {
    for decorator in ["property", "cached_property", "functools.cached_property"] {
        let code = format!(
            "class C:\n    @{decorator}\n    def url(self):\n        return 'http://a/x'\n\n{LOAD}"
        );
        check(&code, &["http://a/x"]);
    }
    for (methods, end, expected) in [
        // Of the object, of another property and of a method.
        (
            "    def __init__(self, b):\n        self.b = b\n\n    @property\n    def url(self):\n        return self.b\n\n",
            "C('http://a/x').load()\nC('http://b/x').load()\n",
            &["http://a/x", "http://b/x"] as &[_],
        ),
        (
            "    @property\n    def url(self):\n        return self.z\n\n    @property\n    def z(self):\n        return self.find()\n\n    def find(self):\n        return 'http://a/x'\n\n",
            "",
            &["http://a/x"],
        ),
        (
            "    @property\n    def url(self):\n        if self.x:\n            return 'http://a/x'\n        return 'http://b/x'\n\n",
            "",
            &["http://a/x", "http://b/x"],
        ),
    ] {
        check(&format!("class C:\n{methods}{LOAD}\n{end}"), expected);
    }
    // The constructor reads it, but not before it sets what the property needs.
    let load = LOAD.replace("url", "z");
    for (method, expected) in [
        ("return 'http://a/x'", &["http://a/x"] as &[_]),
        ("return self.b or 'http://b/x'", &[]),
    ] {
        let code = format!(
            "class C:\n    def __init__(self, b):\n        self.z = self.url\n        self.b = b\n\n    @property\n    def url(self):\n        {method}\n\n{load}\nC('http://a/x').load()\n"
        );
        let mut urls = found(&code, &[])[0].clone();
        urls.retain(|url| url.starts_with("http"));
        assert_eq!(urls, expected, "{code}");
    }
    let conf =
        "class C:\n    @property\n    def url(self):\n        return 'http://a/x'\n\nconf = C()\n";
    check(
        &format!("{conf}\ndef go():\n    USE(conf.url)\n"),
        &["http://a/x"],
    );
    check(
        &format!(
            "{conf}\nclass E:\n    def __init__(self):\n        self.c = C()\n\n    def go(self):\n        USE(self.c.url)\n"
        ),
        &["http://a/x"],
    );
}

#[test]
fn a_property_without_a_known_value() {
    for body in ["read()", "self.read().url", "self.url", "None"] {
        let code = format!(
            "class C:\n    @property\n    def url(self):\n        return {body}\n\n{LOAD}\nclass Z:\n    @property\n    def url(self):\n        return 'http://z/x'\n"
        );
        let [urls, topics] = found(&code, &[]);
        assert!(!urls.iter().any(|url| url.contains("http://z/x")), "{code}");
        assert_eq!(topics, [""; 0], "{code}");
    }
}

#[test]
fn a_nested_function_sees_the_object_of_its_method() {
    let class = "class C:\n    def __init__(self, b):\n        self.b = b\n\n    def find(self):\n        return self.b\n\n    def load(self):\n";
    let objects = "\nC('http://a/x').load()\nC('http://b/x').load()\n";
    for nested in [
        "        def go():\n            USE(self.find())\n        go()\n",
        "        async def go():\n            USE(self.find())\n        run(go())\n",
        "        def go():\n            def deep():\n                USE(self.find())\n            deep()\n        go()\n",
        "        go = lambda: USE(self.find())\n        go()\n",
    ] {
        check(
            &format!("{class}{nested}{objects}"),
            &["http://a/x", "http://b/x"],
        );
    }
    // Another object.
    let other = "        def go(self):\n            USE(self.find())\n        go(other())\n";
    let [urls, topics] = found(&format!("{class}{other}{objects}"), &[]);
    assert!(!urls.iter().any(|url| url.contains("http")), "{urls:?}");
    assert_eq!(topics, [""; 0]);
}

/// `C` and its subclass `D`, both with their own `find`.
const REPLACED: &str = "class C:\n    def find(self):\n        return 'http://c/x'\n\n    def load(self):\n        USE(self.find())\n\nclass D(C):\n    def find(self):\n        return 'http://d/x'\n\n";

#[test]
fn the_class_of_the_object_says_which_method_runs() {
    for (end, expected) in [
        ("", &["http://c/x", "http://d/x"] as &[_]),
        ("D().load()\n", &["http://d/x"]),
        ("def go():\n    d = D()\n    d.load()\n", &["http://d/x"]),
        ("C().load()\n", &["http://c/x", "http://d/x"]),
        ("C().load()\nD().load()\n", &["http://c/x", "http://d/x"]),
        // The nearest one.
        ("class E(D):\n    pass\n\nE().load()\n", &["http://d/x"]),
        (
            "class E(D):\n    def find(self):\n        return 'http://e/x'\n\nE().load()\n",
            &["http://e/x"],
        ),
        // The one of the base class.
        (
            "class E(D):\n    def find(self):\n        return super().find()\n\nclass F(E):\n    pass\n\nF().load()\n",
            &["http://d/x"],
        ),
    ] {
        check(&format!("{REPLACED}{end}"), expected);
    }
    // One in a test is no object of the running system.
    let (base, test) = REPLACED.split_once("class D").unwrap_or_default();
    let test = format!("from m import C\n\nclass D{test}\nD().load()\n");
    let [urls, _] = found(base, &[("svc/tests/test_m.py", &test)]);
    assert_eq!(urls, ["http://c/x"]);
}

/// The method can be behind another one, which both classes share.
#[test]
fn a_replaced_method_behind_a_helper() {
    let code = REPLACED.replace(
        "USE(self.find())",
        "USE(self.sub())\n\n    def sub(self):\n        return self.find()",
    );
    check(&code, &["http://c/x", "http://d/x"]);
    check(&format!("{code}D().load()\n"), &["http://d/x"]);
}

#[test]
fn an_abstract_method_has_the_values_of_the_subclasses() {
    for body in [
        "raise NotImplementedError",
        "raise NotImplementedError('find')",
        "pass",
        "...",
        "'''Gives the base.'''",
    ] {
        let code = REPLACED.replacen("return 'http://c/x'", body, 1);
        check(&code, &["http://d/x"]);
        let second = "class E(C):\n    def find(self):\n        return 'http://e/x'\n";
        check(&format!("{code}{second}"), &["http://d/x", "http://e/x"]);
    }
    let code = REPLACED.replacen("    def find", "    @abc.abstractmethod\n    def find", 1);
    check(&code, &["http://d/x"]);
}

#[test]
fn a_property_that_a_subclass_replaces() {
    let property =
        |value: &str| format!("    @property\n    def url(self):\n        return {value}\n\n");
    let base = format!(
        "class C:\n{}{LOAD}\nclass D(C):\n",
        property("'http://c/x'")
    );
    let code = format!("{base}{}", property("'http://d/x'"));
    check(&code, &["http://c/x", "http://d/x"]);
    check(&format!("{code}D().load()\n"), &["http://d/x"]);
    check(
        &format!("{base}    url = 'http://d/x'\n\nD().load()\n"),
        &["http://d/x"],
    );
}

/// Each service has the subclass that it makes.
#[test]
fn subclasses_of_two_services() {
    let lib = "class C:\n    def find(self):\n        raise NotImplementedError\n\n    def load(self):\n        requests.get(self.find())\n";
    let sub = |base: &str| {
        format!(
            "from lib.base import C\n\nclass D(C):\n    def find(self):\n        return 'http://{base}/x'\n\nD().load()\n"
        )
    };
    let (one, two) = (sub("a"), sub("b"));
    let [urls, _] = found(
        "",
        &[("lib/base.py", lib), ("one/m.py", &one), ("two/m.py", &two)],
    );
    assert_eq!(urls, ["http://a/x", "http://b/x"]);
}

#[test]
fn a_method_called_on_a_class_runs_on_that_one() {
    let named = "class Q:\n    @classmethod\n    def base(cls):\n        return 'http://q/x'\n\n    @classmethod\n    def url(cls):\n        return cls.base()\n\nclass Q2(Q):\n    @classmethod\n    def base(cls):\n        return 'http://q2/x'\n\n";
    check(
        &format!("{named}def go():\n    USE(Q.url())\n"),
        &["http://q/x"],
    );
    // Also from an object of another class.
    let code = REPLACED.replace("USE(self.find())", "self.find()\n        USE(Q.url())");
    check(&format!("{named}{code}D().load()\n"), &["http://q/x"]);
}

/// A framework can make objects of a subclass, also if the code makes one of its base.
#[test]
fn a_subclass_that_no_code_makes() {
    let code = format!(
        "class C:\n    url = 'http://c/x'\n\n{LOAD}\nclass D(C):\n    url = 'http://d/x'\n\nC().load()\n"
    );
    check(&code, &["http://c/x", "http://d/x"]);
}

#[test]
fn two_methods_with_the_same_nested_function() {
    let class = |name: &str, method: &str| {
        format!(
            "class {name}:\n    def find(self):\n        return 'http://{name}/x'\n\n    def {method}(self):\n        def go():\n            USE(self.find())\n        go()\n\n"
        )
    };
    let [urls, topics] = found(&(class("A", "load") + &class("B", "fetch")), &[]);
    assert_eq!(urls, ["http://A/x", "http://B/x"]);
    assert_eq!(topics, urls);
}

#[test]
fn a_subclass_that_repeats_a_method() {
    let client = "class Client:\n    def __init__(self, base):\n        self.base = base\n\n    def get(self):\n        USE(self.base + '/x')\n\n";
    let make = "    def client(self):\n        return Client('http://a')\n\n";
    let code = format!(
        "{client}class C:\n{make}    def go(self):\n        self.client().get()\n\nclass D(C):\n{make}C().go()\nD().go()\n"
    );
    let [urls, _] = found(&code, &[]);
    assert_eq!(urls, ["http://a/x"]);
}

#[test]
fn two_functions_with_the_same_nested_helper() {
    let function = |name: &str| {
        format!(
            "def {name}():\n    def url(path, host='http://a'):\n        return host + path\n    USE(url('/x'))\n\n"
        )
    };
    let [urls, _] = found(&(function("one") + &function("two")), &[]);
    assert_eq!(urls, ["http://a/x"]);
}

#[test]
fn setters_and_fields_that_change_a_property() {
    // The value depends on `self.url = ..`.
    let setter = "class C:\n    def __init__(self):\n        self.url = 'http://a/x'\n\n    @property\n    def url(self):\n        return self._u or 'http://b/x'\n\n    @url.setter\n    def url(self, v):\n        self._u = v\n\n";
    // The field has the value that is passed.
    let field = "@dataclass\nclass C:\n    host: str = 'http://b/x'\n\n    def __post_init__(self):\n        self.z = self.url\n\n    @property\n    def url(self):\n        return self.host\n\nC(host='http://a/x').load()\n";
    // Two classes of one name.
    let two = "class C:\n    @property\n    def url(self):\n        return 'http://b/x'\n\nclass C:\n    @property\n    def url(self):\n        return 'http://a/x'\n\n";
    for code in [setter, two] {
        let found = found(&format!("{code}{LOAD}"), &[]).concat();
        assert!(!found.contains(&"http://b/x".to_string()), "{code}");
    }
    let load = LOAD.replace("url", "z");
    let code = field.replace("\nC(host", &format!("\n{load}\nC(host"));
    check(&code, &["http://a/x"]);
    // It says nothing about the value.
    let setter = "    @url.setter\n    def url(self, v):\n        pass\n\n";
    let property = |value: &str| {
        format!("    @property\n    def url(self):\n        return 'http://{value}/x'\n\n")
    };
    let code = format!(
        "class C:\n{}{setter}{LOAD}\nclass D(C):\n{}",
        property("a"),
        property("b")
    );
    check(&code, &["http://a/x", "http://b/x"]);
}

#[test]
fn an_empty_hook_is_no_abstract_method() {
    let code = REPLACED
        .replace("USE(", "self.hook()\n        USE(")
        .replace("class D(C):\n", "    def hook(self):\n        pass\n\nclass D(C):\n    def hook(self):\n        print(1)\n\n");
    check(&code, &["http://c/x", "http://d/x"]);
}

/// Each class needs one more call, not one for each class of the call around it.
#[test]
fn calls_of_replaced_methods_in_each_other() {
    let method = "    def w(self, a):\n        return a\n\n";
    let call = (0..12).fold("'http://a/x'".to_string(), |a, _| format!("self.w({a})"));
    let mut code = format!("class C:\n{method}    def load(self):\n        USE({call})\n\n");
    for i in 0..20 {
        code += &format!("class D{i}(C):\n{method}");
    }
    check(&code, &["http://a/x"]);
}

#[test]
fn a_class_method_that_makes_the_object() {
    let class = |make: &str| {
        format!(
            "class Q:\n    def __init__(self, u):\n        self.u = u\n\n    @classmethod\n    def make(cls):\n        return cls('http://q/x')\n\n    def find(self):\n        return 1\n\n    def other(self):\n        self.find()\n\nclass Q2(Q):\n    def find(self):\n        return 2\n{make}\n"
        )
    };
    check(
        &format!("{}def go():\n    c = Q.make()\n    USE(c.u)\n", class("")),
        &["http://q/x"],
    );
    let own = "\n    def load(self):\n        USE(Q.name())\n\n    @classmethod\n    def name(cls):\n        return cls.base()\n\n    @classmethod\n    def base(cls):\n        return 'http://q/x'\n\nclass Q3(Q2):\n    @classmethod\n    def base(cls):\n        return 'http://q3/x'\n\nQ3().load()\n";
    // `Q2.name` runs on `Q2`, also from an object of `Q3`.
    check(&class(&own.replace("Q.name", "Q2.name")), &["http://q/x"]);
}

#[test]
fn a_class_with_a_first_base_that_is_not_known() {
    for end in ["", "D().load()\n"] {
        let code = REPLACED.split("class D").next().unwrap_or_default();
        let code =
            format!("import threading\n\n{code}class D(threading.Thread, C):\n    pass\n\n{end}");
        check(&code, &["http://c/x"]);
    }
}

#[test]
fn a_property_beside_other_uses_of_its_name() {
    let code = format!(
        "class C:\n    timeout = settings.url\n    conf = Conf(url='zz')\n\n    @property  # noqa\n    def url(self):\n        return 'http://a/x'\n\n{LOAD}\nclass D(C):\n    url: str\n    conf = Conf(url='z')\n\nD().load()\n"
    );
    check(&code, &["http://a/x"]);
}

#[test]
fn a_message_before_not_implemented() {
    let body = "text = 'missing'\n        raise NotImplementedError(text)";
    check(
        &REPLACED.replacen("return 'http://c/x'", body, 1),
        &["http://d/x"],
    );
}

/// `find = other` in the subclass is not the method of its base.
#[test]
fn a_method_that_a_variable_replaces() {
    let code = REPLACED.split("class D").next().unwrap_or_default();
    let code = format!("{code}class D(C):\n    find = other\n\nD().load()\n");
    let [urls, topics] = found(&code, &[]);
    assert!(!urls.contains(&"http://c/x".to_string()), "{urls:?}");
    assert_eq!(topics, [""; 0]);
}
