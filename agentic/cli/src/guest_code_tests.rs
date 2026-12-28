//! Code in the folder of one service that another one runs with its own values (#311).

use crate::shared_code_tests::{GET, client, points};

/// `points` where `alpha/client.py` holds the class `C` and alpha and omega run these lines.
fn points_of(client: &str, [alpha, omega]: [&str; 2], more: &[(&str, &str)]) -> Vec<String> {
    let uses = |call: &str| format!("from alpha.client import C\n\n\ndef go(v):\n    {call}\n");
    let [alpha, omega] = [alpha, omega].map(uses);
    let mut files = vec![("alpha/client.py", client), ("omega/m.py", omega.as_str())];
    if !alpha.contains("pass") {
        files.push(("alpha/m.py", &alpha));
    }
    files.extend(more);
    points("", &files)
}

const A: &str = "C('http://a').load()";
const B: &str = "C('http://b').load()";

#[test]
fn an_address_counts_for_the_service_that_gives_it() {
    for (uses, expected) in [
        ([A, B], vec!["alpha http://a/items", "omega http://b/items"]),
        ([A, A], vec!["alpha http://a/items", "omega http://a/items"]),
        // alpha does not use its class.
        (["pass", B], vec!["omega http://b/items"]),
        // Whatever alpha runs can have this address.
        (
            ["print(C)", B],
            vec!["alpha http://b/items", "omega http://b/items"],
        ),
    ] {
        assert_eq!(points_of(&client(GET), uses, &[]), expected, "{uses:?}");
    }
}

#[test]
fn topics_and_consumers_too() {
    for used in ["producer.send(self.base, key)", "KafkaConsumer(self.base)"] {
        let got = points_of(&client(used), ["C('a').load()", "C('b').load()"], &[]);
        assert_eq!(got, ["alpha a", "omega b"], "{used}");
    }
}

#[test]
fn what_a_caller_passes_counts_for_it() {
    let function = "import requests\n\n\ndef C(base):\n    requests.get(base + '/items')\n";
    let got = points_of(function, ["C('http://a')", "C('http://b')"], &[]);
    assert_eq!(got, ["alpha http://a/items", "omega http://b/items"]);
}

#[test]
fn an_address_of_the_class_itself_stays() {
    let own = |set: &str| client(GET).replace("self.base = base", set);
    let default = client(GET).replace("self, base", "self, base='http://a'");
    for (client, call) in [
        (own("self.base = 'http://a'"), B),
        (own("self.base = 'http://a'"), "C(None).load()"),
        (default, "C().load()"),
    ] {
        let got = points_of(&client, ["pass", call], &[]);
        assert_eq!(got, ["alpha http://a/items"], "{client}");
    }
}

#[test]
fn unsure_cases_stay() {
    let make = "from alpha.client import C\n\n\ndef make(base):\n    return C(base)\n";
    let imported = "from omega.m import go\n\n\ndef run():\n    go(1)\n";
    // Files of two services give the address together.
    let call = "from alpha.make import make; make('http://b').load()";
    let got = points_of(&client(GET), ["pass", call], &[("alpha/make.py", make)]);
    assert_eq!(got, ["alpha http://b/items"]);
    // alpha runs the code of omega.
    let got = points_of(&client(GET), ["pass", B], &[("alpha/run.py", imported)]);
    assert_eq!(got, ["alpha http://b/items"]);
    // No service has the file.
    let tool = format!("from alpha.client import C\n\n{B}\n");
    let got = points_of(&client(GET), ["pass", "pass"], &[("tools/run.py", &tool)]);
    assert_eq!(got, ["alpha http://b/items"]);
}

#[test]
fn only_a_given_host_moves() {
    let own = |used: &str| client("pass").replace("        pass", used);
    for (used, call, expected) in [
        // Only one of the addresses is given.
        (
            "        url = 'http://a/items'\n        if key:\n            url = self.base + '/items'\n        requests.get(url)",
            B,
            vec!["alpha http://a/items", "omega http://b/items"],
        ),
        (
            "        requests.request(self.base, 'http://a/items')",
            "C('POST').load()",
            vec!["alpha http://a/items"],
        ),
        (
            "        requests.get(f'http://a{self.base}')",
            "C('/items').load()",
            vec!["alpha http://a/items"],
        ),
        (
            "        host = pick()\n        requests.get(\"http://\" + host + self.base)",
            "C('/items').load()",
            vec!["alpha http://host/items"],
        ),
    ] {
        assert_eq!(
            points_of(&own(used), ["pass", call], &[]),
            expected,
            "{used}"
        );
    }
}

#[test]
fn a_guest_has_what_its_callers_pass() {
    let class = client("requests.get(self.base + '/' + key)");
    let got = points_of(&class, ["pass", "C('http://b').load('items')"], &[]);
    assert_eq!(got, ["omega http://b/items"]);
}

#[test]
fn use_through_shared_code_is_use() {
    let shared = ("common/all.py", "from alpha.client import C\n\nx = [C]\n");
    let main = ("alpha/main.py", "from common.all import x\n");
    let got = points_of(&client(GET), ["pass", B], &[shared, main]);
    assert_eq!(got, ["alpha http://b/items", "omega http://b/items"]);
}

#[test]
fn a_constant_destination_stays_whatever_else_is_given() {
    let helper = "self._emit('t')\n\n    def _emit(self, topic):\n        producer.send(topic, 1)";
    let exchange = "ch.basic_publish(exchange='e', routing_key=self.base, body=1)";
    for (used, expected) in [
        (
            "requests.get(f'http://a:{self.base}/x')",
            "alpha http://a:80/x",
        ),
        (
            "requests.get(f'http://a.{self.base}/x')",
            "alpha http://a.80/x",
        ),
        (helper, "alpha t"),
        (exchange, "alpha e:80"),
    ] {
        let got = points_of(&client(used), ["pass", "C('80').load()"], &[]);
        assert_eq!(got, [expected], "{used}");
    }
}

#[test]
fn a_call_that_leads_to_another_request_does_not_move() {
    let shared = "import requests\n\n\ndef get(url):\n    requests.get(url + '/v1')\n";
    let class = client("get(self.base + '/items')")
        .replace("import pika", "from common.http import get\nimport pika");
    let uses = "import common.http\n\nC('http://b').load()";
    let got = points_of(
        &class,
        ["pass", "C('http://b').load()"],
        &[("common/http.py", shared), ("omega/n.py", uses)],
    );
    assert!(
        !got.contains(&"omega http://b/items".to_string()),
        "{got:?}"
    );
}
