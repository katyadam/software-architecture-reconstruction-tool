//! `requests.request(method, url)`: the method is an argument of the call (#314).

use super::python_attributes::evaluated;

/// Method and target of each call in `code`, after a line with the import and the host.
fn found(code: &str) -> Vec<String> {
    let code = format!("import requests\nHOST = 'http://beta'\nVERB = 'GET'\n{code}\n");
    let calls = evaluated(&[("svc/m.py", &code)]).restcalls.into_iter();
    let found = calls.map(|call| format!("{} {}", call.http_method.as_str(), call.target_uri));
    let mut found: Vec<_> = found.collect();
    found.sort();
    found
}

fn in_function(body: &str) -> Vec<String> {
    found(&format!("def go(item, flag, options=None):\n    {body}"))
}

#[test]
fn forms_of_the_call() {
    for call in [
        "requests.request('GET', HOST + '/items')",
        "requests.request('get', f'{HOST}/items')",
        "requests.request(method='GET', url=HOST + '/items')",
        "requests.request(url=HOST + '/items', method='GET')",
        "requests.request('GET', url='http://beta/items', timeout=3)",
        "session.request('GET', '{}/items'.format(HOST))",
        "request('GET', '%s/items' % HOST)",
        "httpx.stream('GET', HOST + '/items')",
        "client.request(HOST + '/items', item, method='GET')",
        "client.request(HOST + '/items', method=VERB)",
    ] {
        assert_eq!(in_function(call), ["GET http://beta/items"], "{call}");
    }
}

#[test]
fn forms_of_the_method() {
    let request = |method: &str| format!("requests.request({method}, HOST + '/items')");
    for method in [
        "VERB",
        "VERB.upper()",
        "HTTPMethod.GET",
        "HTTPMethod.GET.value",
    ] {
        let got = in_function(&request(method));
        assert_eq!(got, ["GET http://beta/items"], "{method}");
    }
    let local = format!("verb = 'post'\n    {}", request("verb.upper()"));
    assert_eq!(in_function(&local), ["POST http://beta/items"]);
    let both = format!(
        "verb = 'GET'\n    if flag:\n        verb = 'PUT'\n    {}",
        request("verb")
    );
    let expected = ["GET http://beta/items", "PUT http://beta/items"];
    assert_eq!(in_function(&both), expected);
    let either = request("'GET' if flag else 'PUT'");
    assert_eq!(in_function(&either), expected);
    let member = "MEMBER = HTTPMethod.GET\ndef go(flag):\n    ";
    let got = found(&format!("{member}{}", request("MEMBER")));
    assert_eq!(got, ["GET http://beta/items"]);
    let members = format!("{member}{}", request("MEMBER if flag else HTTPMethod.PUT"));
    assert_eq!(found(&members), expected);
    let helper = "def verb():\n    return 'GET'\n\ndef go():\n    ";
    let got = found(&format!("{helper}{}", request("verb()")));
    assert_eq!(got, ["GET http://beta/items"]);
}

#[test]
fn an_unknown_method_needs_a_known_host() {
    let known = in_function("requests.request(item, HOST + '/items')");
    assert_eq!(known, ["UNKNOWN http://beta/items"]);
    for method in [
        "item or 'GET'",
        "'GET' if flag else item",
        "item['m']",
        "item.m()",
    ] {
        let call = format!("requests.request({method}, HOST + '/items')");
        assert_eq!(in_function(&call), known, "{method}");
    }
    let wrapper = "def call(verb, path):\n    requests.request(verb, 'http://beta' + path)\n";
    let got = found(&format!("{wrapper}def go(item):\n    call(item, '/items')"));
    assert_eq!(got, ["UNKNOWN 'http://beta'/items"]);
    let helper = "def verb(x):\n    return x or 'GET'\ndef go(item):\n    requests.request(verb(item), HOST + '/items')";
    assert_eq!(found(helper), known);
    let either = "M = os.environ['M']\ndef go(flag):\n    verb = 'GET'\n    if flag:\n        verb = M\n    requests.request(verb, HOST + '/items')";
    let expected = ["GET http://beta/items", "UNKNOWN http://beta/items"];
    assert_eq!(found(either), expected);
    let setting = "M = os.getenv('M', 'GET')\ndef go():\n    requests.request(M, HOST + '/items')";
    assert_eq!(found(setting), known);
    for call in [
        "requests.request(item, '/items')",
        "handler.request(item, flag)",
        "nc.request(item, b'/items')",
        "handler.request(options, '/items')",
        "session.request(item, 'http://' + flag + '/items')",
    ] {
        assert_eq!(in_function(call), [""; 0], "{call}");
    }
}

#[test]
fn other_functions_with_this_name() {
    for call in [
        "nc.request('help.please', b'/items')",
        "rpc.request('items/get', 'http://beta/items')",
        "handler.request(item)",
        "request.stream()",
        "requests.request('GET')",
        "requests.request('GET', headers=item)",
        "requests.request('GET', **item)",
        "requests.request(*item)",
        "rpc.request(HOST, 'http://beta/items')",
        "config.get('delete', '/items')",
    ] {
        assert_eq!(in_function(call), [""; 0], "{call}");
    }
}

/// The text of `conf` is not known for an object of the subclass, which replaces `load`.
#[test]
fn helper_that_url_and_method_share() {
    let code = "class C:\n    def load(self):\n        return HOST\n\n    def conf(self, x):\n        return self.load()\n\n    def verb(self):\n        x = self.conf('x')\n        return 'GET'\n\n    def go(self):\n        requests.request(self.verb(), self.conf('url') + '/items')\n\nclass D(C):\n    def load(self):\n        return read()\n";
    assert!(found(code).contains(&"GET http://beta/items".to_string()));
}

/// The value of a constant counts more than its name.
#[test]
fn constant_with_the_name_of_a_method() {
    let code = "import requests\nimport topics\ndef go():\n    requests.request(topics.DELETE, 'http://beta/items')\n    requests.request(topics.PUT, 'http://beta/items')\n";
    let topics = "DELETE = 'items.deleted'\nPUT = 'POST'\n";
    let calls = evaluated(&[("svc/m.py", code), ("svc/topics.py", topics)]).restcalls;
    let methods: Vec<_> = calls.iter().map(|call| call.http_method.as_str()).collect();
    assert_eq!(methods, ["POST"]);
}

/// The URL of `urllib.request.Request` stays the first argument.
#[test]
fn request_object_with_a_method() {
    let code = "from urllib.request import Request\ndef go():\n    Request('{}/items'.format(HOST), method='PUT')";
    assert_eq!(found(code), ["PUT http://beta/items"]);
}

const CALL: &str = "def call(method, path):\n    return requests.request(method, HOST + path)\n\n";

#[test]
fn a_wrapper_gets_method_and_path() {
    let items = |method: &str| format!("{method} http://beta/items");
    for (callers, expected) in [
        ("call('GET', '/items')", vec![items("GET")]),
        (
            "call(path='/items', method='delete')",
            vec![items("DELETE")],
        ),
        (
            "call('GET', '/items')\ncall('POST', '/items')",
            vec![items("GET"), items("POST")],
        ),
        (
            "def get(path):\n    return call('GET', path)\n\nget('/items')",
            vec![items("GET")],
        ),
        (
            "def go(verb):\n    call(verb, '/items')",
            vec![items("UNKNOWN")],
        ),
    ] {
        assert_eq!(found(&format!("{CALL}{callers}")), expected, "{callers}");
    }
}

#[test]
fn a_wrapper_gets_method_and_url() {
    for (wrapper, caller) in [
        ("method, url", "call('GET', HOST + '/items')"),
        ("url, method='GET'", "call(HOST + '/items')"),
    ] {
        let code = format!(
            "def call({wrapper}):\n    return requests.request(method.upper(), url)\n\n{caller}"
        );
        assert_eq!(found(&code), ["GET http://beta/items"], "{code}");
    }
}

/// Two callers, and two objects.
#[test]
fn method_and_url_belong_together() {
    let expected = ["GET http://c/x", "POST http://b/x"];
    let wrapper = "def call(method, url):\n    requests.request(method, url)\n";
    let calls = "call('POST', 'http://b/x')\ncall('GET', 'http://c/x')";
    assert_eq!(found(&format!("{wrapper}{calls}")), expected);
    let class = "class C:\n    def __init__(self, base):\n        self.base = base\n\n    def send(self, method, path):\n        requests.request(method, self.base + path)\n\n";
    let calls = "C('http://b').send('POST', '/x')\nC('http://c').send('GET', '/x')";
    assert_eq!(found(&format!("{class}{calls}")), expected);
}

/// `self.request(..)` is no second call.
#[test]
fn a_client_with_its_own_request() {
    let client = "class Client:\n    def __init__(self, base):\n        self.base = base\n\n    def request(self, method, path):\n        return requests.request(method, self.base + path)\n\n    def items(self):\n        return self.request('GET', '/items')\n\n    def get(self, path):\n        return self.request('GET', path)\n\n";
    for call in ["items()", "get('/items')", "request('GET', '/items')"] {
        let code = format!("{client}def go():\n    c = Client(HOST)\n    c.{call}");
        let mut got = found(&code);
        // Without a caller of `get`.
        got.retain(|call| !call.ends_with("{path}"));
        assert_eq!(got, ["GET http://beta/items"], "{call}");
    }
}
