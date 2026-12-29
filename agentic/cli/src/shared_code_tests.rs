//! Values in code that several services share: each counts for the services that give it (#293).

use std::collections::{BTreeSet, HashMap};
use std::fs;

use agentic_matcher::plan;
use agentic_models::{CodeElement, ConnectionPoint};
use models::ConfigurationData;
use models::configuration::ServiceDescription;

use crate::extract::extract;

/// What each of the services alpha, omega and theta calls, sends and receives, as
/// `<service> <target>`. `common/client.py` holds `shared`.
pub(crate) fn points(shared: &str, files: &[(&str, &str)]) -> Vec<String> {
    let dir = tempfile::tempdir().expect("directory");
    for (path, code) in files.iter().chain([&("common/client.py", shared)]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        fs::write(path, code).expect("file");
    }
    let service = |name: &str| ServiceDescription {
        name: name.into(),
        base_dir_path: name.into(),
        ..Default::default()
    };
    let config = ConfigurationData {
        service_descriptions: ["alpha", "omega", "theta"].map(service).into(),
    };
    let found = extract(dir.path(), &config.service_descriptions, &HashMap::new()).expect("ir");
    let plan = plan(&found.ir, &config, &found.attribution, &[], false).expect("plan");
    let receivers = plan.receivers.clone();
    // Nothing answers, so that every call stays unmatched.
    let (matches, _) = plan.finish(vec![], vec![], vec![]);
    let calls = matches.unmatched.into_iter().map(|u| u.point);
    let text = |p: ConnectionPoint| {
        let target = match p.element {
            CodeElement::RestCall(call) => call.target_uri,
            CodeElement::Message(edge) => edge.destination,
            other => panic!("{other:?}"),
        };
        format!("{} {target}", p.service.0)
    };
    let mut points: Vec<_> = calls.chain(receivers).map(text).collect();
    points.sort();
    points
}

/// A client whose constructor gets `base`, with `<USE>` in a method.
pub(crate) fn client(used: &str) -> String {
    format!(
        "import pika\nimport requests\nfrom kafka import KafkaConsumer, KafkaProducer\n\n\
         producer = KafkaProducer()\nch = pika.BlockingConnection().channel()\n\n\n\
         class C:\n    def __init__(self, base):\n        self.base = base\n\n    \
         def load(self, key=None):\n        {used}\n"
    )
}

pub(crate) const GET: &str = "requests.get(self.base + '/items')";

fn uses(call: &str) -> String {
    format!("from common.client import C\n\n\ndef go(v):\n    {call}.load()\n")
}

/// `points` where alpha, omega and theta run these lines.
fn points_of(used: &str, [alpha, omega, theta]: [&str; 3]) -> Vec<String> {
    let [alpha, omega, theta] = [alpha, omega, theta].map(uses);
    let files = [
        ("alpha/m.py", alpha.as_str()),
        ("omega/m.py", &omega),
        ("theta/m.py", &theta),
    ];
    points(&client(used), &files)
}

#[test]
fn each_service_has_the_values_of_its_objects() {
    for (used, end) in [
        (GET, "/items"),
        ("producer.send(self.base, key)", ""),
        ("KafkaConsumer(self.base)", ""),
    ] {
        let got = points_of(used, ["C('a')", "C('b')", "C('a')"]);
        let expected = ["alpha a", "omega b", "theta a"].map(|p| format!("{p}{end}"));
        assert_eq!(got, expected, "{used}");
    }
}

#[test]
fn a_service_without_a_known_value_keeps_all() {
    for theta in ["C(v.url)", "print(C)"] {
        let got = points_of(GET, ["C('a')", "C('b')", theta]);
        assert_eq!(got[..2], ["alpha a/items", "omega b/items"], "{theta}");
        let all = ["theta a/items", "theta b/items"].map(String::from);
        assert!(all.iter().all(|p| got.contains(p)), "{got:?}");
    }
    let local = "url = self.base + '/items'\n        requests.get(url)";
    let got = points_of(local, ["C('a')", "C('b')", "C(v.url)"]);
    assert_eq!(
        got,
        [
            "alpha a/items",
            "omega b/items",
            "theta a/items",
            "theta b/items",
            "theta {self.base}/items"
        ]
    );
}

#[test]
fn shared_code_makes_the_object() {
    let api = "from common.client import C\n\n\nclass Api:\n    def __init__(self, base):\n        \
               self.c = C(base)\n\n    def load(self):\n        self.c.load()\n";
    let make = "from common.client import C\n\n\ndef make():\n    return C('d')\n";
    let through = |base: &str| {
        format!("from common.api import Api\n\n\ndef go():\n    Api('{base}').load()\n")
    };
    let (alpha, omega) = (through("a"), through("b"));
    let theta = "from common.factory import make\n\n\ndef go():\n    make().load()\n";
    let files = [
        ("common/api.py", api),
        ("common/factory.py", make),
        ("alpha/m.py", alpha.as_str()),
        ("omega/m.py", &omega),
        ("theta/m.py", theta),
    ];
    let got = points(&client(GET), &files);
    assert_eq!(got, ["alpha a/items", "omega b/items", "theta d/items"]);
}

/// Two values that are not known in different ways, and two that do not matter.
#[test]
fn what_a_service_gives_is_judged_by_what_counts() {
    let theta = "C('http://' + v.host)";
    let got = points_of(GET, ["C('http://a')", "C('http://b')", theta]);
    assert_eq!(got[..2], ["alpha http://a/items", "omega http://b/items"]);
    assert_eq!(got[2..4], ["theta http://a/items", "theta http://b/items"]);
    let path = "requests.get(f'{self.base}/{key}')";
    let got = points_of(path, ["C('a')", "C('b')", "C('b')"]);
    assert_eq!(got, ["alpha a/{key}", "omega b/{key}", "theta b/{key}"]);
    let publish = "ch.basic_publish(exchange=self.base, routing_key=key.name, body=1)";
    let got = points_of(publish, ["C('a')", "C('b')", "C('b')"]);
    let expected = ["alpha a:key.name", "omega b:key.name", "theta b:key.name"];
    assert_eq!(got, expected);
}

/// Both results with a fallback, the first of which every service has.
#[test]
fn a_common_result_says_nothing_about_the_others() {
    let used = "if key:\n            url = 'f/items'\n        else:\n            \
                url = self.base + '/items'\n        requests.get(url)";
    let got = points_of(used, ["C('a')", "C('b')", "C(v.url)"]);
    let of = |service: &str| {
        let own = got.iter().filter_map(|p| p.strip_prefix(service));
        own.filter(|target| target.contains("items"))
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(of("alpha "), ["a/items", "f/items"].into());
    assert_eq!(of("omega "), ["b/items", "f/items"].into());
    let open = "{self.base}/items";
    assert_eq!(of("theta "), ["a/items", "b/items", "f/items", open].into());
}

#[test]
fn an_object_in_shared_code_does_not_replace_an_unknown_one() {
    let shared = client(GET) + "\n\ndefault = C('d')\n";
    let (alpha, theta) = (uses("C('a')"), uses("C(v.url)"));
    let files = [("alpha/m.py", alpha.as_str()), ("theta/m.py", &theta)];
    let got = points(&shared, &files);
    let all = [
        "alpha a/items",
        "alpha d/items",
        "theta a/items",
        "theta d/items",
    ];
    assert_eq!(got[..4], all, "{got:?}");
}

#[test]
fn a_factory_of_another_service() {
    let make = "from common.client import C\n\n\ndef make():\n    return C('d')\n";
    let omega = uses("C('b')") + "\n\nfrom alpha.factory import make\n\nmake().load()\n";
    let alpha = uses("C('a')");
    let files = [
        ("alpha/factory.py", make),
        ("alpha/m.py", alpha.as_str()),
        ("omega/m.py", &omega),
    ];
    let got = points(&client(GET), &files);
    let expected = [
        "alpha a/items",
        "alpha d/items",
        "omega b/items",
        "omega d/items",
    ];
    assert_eq!(got, expected);
    // It does not tell what omega does with an unknown address.
    let (omega, theta) = (omega.replace("C('b')", "C(v.url)"), uses("C('b')"));
    let files = [
        files[0],
        files[1],
        ("omega/m.py", &omega),
        ("theta/m.py", &theta),
    ];
    let got = points(&client(GET), &files);
    assert!(got.contains(&"omega b/items".to_string()), "{got:?}");
}

/// Nobody has to make an object for a static method, but a class method can make one of a subclass.
#[test]
fn methods_that_run_without_an_object() {
    let clients = "from common.client import C\n\n\nclass Clients:\n    @staticmethod\n    \
                   def orders():\n        return C('d')\n";
    let alpha = "from common.clients import Clients\n\n\nx = Clients()\n";
    let omega =
        uses("C('b')") + "\n\nfrom common.clients import Clients\n\nClients.orders().load()\n";
    let files = [
        ("common/clients.py", clients),
        ("alpha/m.py", alpha),
        ("omega/m.py", &omega),
    ];
    let got = points(&client(GET), &files);
    assert_eq!(got, ["alpha d/items", "omega b/items", "omega d/items"]);

    let shared = "import requests\n\n\nclass C:\n    base = 'd'\n\n    @classmethod\n    \
                  def make(cls):\n        return cls()\n\n    \
                  def load(self):\n        requests.get(self.base + '/items')\n";
    let own = |base: &str| {
        let class = format!("class Own(C):\n    base = '{base}'\n");
        format!("from common.client import C\n\n\n{class}\n\nOwn.make().load()\n")
    };
    let (alpha, omega) = (own("a"), own("b"));
    let files = [("alpha/m.py", alpha.as_str()), ("omega/m.py", &omega)];
    let got = points(shared, &files);
    assert!(got.contains(&"alpha a/items".to_string()), "{got:?}");
    assert!(!got.contains(&"alpha b/items".to_string()), "{got:?}");
}

#[test]
fn partly_known_addresses() {
    let theta = "C(v.url)";
    let got = points_of(
        GET,
        ["C(f'http://a-{v.env}')", "C(f'http://b:{v.port}')", theta],
    );
    let of = |service: &str| got.iter().filter(|p| p.starts_with(service)).count();
    assert_eq!(
        [of("alpha"), of("omega"), of("theta")],
        [3, 1, 3],
        "{got:?}"
    );
    let got = points_of(GET, ["C(f'http://a-{v.env}')", "print(C)", theta]);
    let of = |service: &str| got.iter().filter(|p| p.starts_with(service)).count();
    assert_eq!(of("theta"), 2, "{got:?}");
}

/// The edge belongs to the caller of the method, its exchange to the maker of the object.
#[test]
fn an_argument_of_one_service_does_not_meet_the_object_of_another() {
    let used = "ch.basic_publish(exchange=self.base, routing_key=key, body=1)";
    let sends = |exchange: &str, key: &str| {
        let import = "from common.client import C\n\n\ndef go():\n";
        format!("{import}    c = C('{exchange}')\n    c.load('{key}')\n")
    };
    let (alpha, omega) = (sends("a", "x"), sends("b", "y"));
    let files = [("alpha/m.py", alpha.as_str()), ("omega/m.py", &omega)];
    assert_eq!(points(&client(used), &files), ["alpha a:x", "omega b:y"]);
}

#[test]
fn code_of_a_service_and_copies_stay() {
    let shared = client(GET);
    let from = |module: &str, base: &str| uses(&format!("C('{base}')")).replace("common", module);
    let (alpha, omega) = (from("alpha", "a"), from("alpha", "b"));
    let files = [
        ("alpha/client.py", shared.as_str()),
        ("alpha/m.py", &alpha),
        ("omega/m.py", &omega),
    ];
    assert_eq!(points("", &files), ["alpha a/items", "alpha b/items"]);
    let copy = from("omega", "b");
    let files = [
        ("alpha/client.py", shared.as_str()),
        ("alpha/m.py", &alpha),
        ("omega/client.py", &shared),
        ("omega/m.py", &copy),
    ];
    assert_eq!(points("", &files), ["alpha a/items", "omega b/items"]);
}

/// Each service calls what its own callers pass, one without a known caller what the code says.
#[test]
fn urls_passed_to_shared_code() {
    let fetch = "import requests\n\n\ndef load(base):\n    requests.get(base + '/items')\n";
    let calls = |argument: &str| {
        format!("from common.client import load\n\n\ndef go(v):\n    load({argument})\n")
    };
    let (alpha, omega, theta) = (calls("'http://a'"), calls("'http://b'"), calls("v.url"));
    let files = [
        ("alpha/m.py", alpha.as_str()),
        ("omega/m.py", &omega),
        ("theta/m.py", &theta),
    ];
    let expected = [
        "alpha http://a/items",
        "omega http://b/items",
        "theta {base}/items",
    ];
    assert_eq!(points(fetch, &files), expected);
}

/// `c.get('/x')` runs the request in shared code and is none itself.
#[test]
fn paths_passed_to_objects_of_shared_code() {
    let shared = "import requests\n\n\nclass C:\n    def __init__(self, base):\n        self.base = base\n\n    \
                  def get(self, path):\n        requests.get(self.base + path)\n";
    let calls = |base: &str, path: &str| {
        let import = "from common.client import C\n\n\ndef go(v):\n";
        format!("{import}    c = C('{base}')\n    c.get('{path}')\n")
    };
    let (alpha, omega) = (calls("http://a", "/x"), calls("http://b", "/y"));
    let files = [("alpha/m.py", alpha.as_str()), ("omega/m.py", &omega)];
    assert_eq!(
        points(shared, &files),
        ["alpha http://a/x", "omega http://b/y"]
    );
}
