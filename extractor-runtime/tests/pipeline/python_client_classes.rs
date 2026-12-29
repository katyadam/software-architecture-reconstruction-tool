//! Client classes that send the requests of others, which hold them in a field (#114).

use super::{default_destinations::edges, python_attributes::evaluated};

const TRANSPORT: &str = "
import httpx

class Transport:
    def __init__(self, resolver, client: httpx.AsyncClient):
        self.resolver = resolver
        self.client = client

    async def request(self, service, method, path, *, json=None):
        base = await self.resolver.resolve(service)
        return await self.client.request(method, base.rstrip('/') + path, json=json)
";
const TYPED: &str = "def __init__(self, t: Transport):\n        self.t = t";
const PLAN: &str = "await self.t.request('b', 'POST', '/plan', json=1)";

/// Method and path of the requests of `Plan` in `a/plan.py`, with `body` in the class and `run` in a
/// method, and of `others`.
fn requests(body: &str, run: &str, others: &[(&str, &str)]) -> Vec<String> {
    let code = format!(
        "from a import base\nfrom a.base import Transport\n\nPOST = 'POST'\n\nclass Plan:\n    {body}\n\n    async def go(self, x):\n        {run}\n"
    );
    let own = [("a/base.py", TRANSPORT), ("a/plan.py", &code)];
    let calls = evaluated(&[&own, others].concat()).restcalls.into_iter();
    let known = calls.filter_map(|call| {
        let (_, path) = call.target_uri.split_once('/')?;
        // Without a caller it is `{base.rstrip('/')}{path}`.
        (!path.contains(['{', '\''])).then(|| format!("{:?} /{path}", call.http_method))
    });
    let mut found: Vec<_> = known.collect();
    found.sort();
    found
}

#[test]
fn class_of_the_field() {
    for body in [
        TYPED,
        "def __init__(self, t: 'Transport'):\n        self.t = t",
        "def __init__(self, t: Transport | None = None):\n        self.t = t",
        "def __init__(self, t: Transport = None):\n        self.t = t or Transport(1, 2)",
        "def __init__(self, t: Transport = None):\n        t = t or Transport(1, 2)\n        self.t = t",
        "def __init__(self, t: 'Transport' | None):\n        self.t = t",
        "def __init__(self, t: Optional['Transport']):\n        self.t = t",
        "def __init__(self, t: base.Transport):\n        self.t = t",
        "def __init__(self, t=None):\n        self.t = t or Transport(1, 2)",
        "def __init__(self, r):\n        t = Transport(r, 2)\n        self.t = t",
        "def __init__(self, t: Transport | None = None):\n        if t is None:\n            t = Transport(1, 2)\n        self.t = t",
    ] {
        assert_eq!(requests(body, PLAN, &[]), ["POST /plan"], "{body}");
    }
    for body in [
        "def __init__(self, t):\n        self.t = t",
        "def __init__(self, t: Queue):\n        self.t = t",
        "def __init__(self, t: Transport):\n        self.t = t\n        self.t = Queue()",
        "def __init__(self, t: Transport):\n        self.t = t\n        setattr(self, 't', Queue())",
        "def __init__(self, t: Transport):\n        t = Queue(t)\n        self.t = t",
        "def __init__(self, t: Transport):\n        self.t = t\n\n    @property\n    def t(self):\n        return Queue()",
        "def __init__(self, t: list[Transport]):\n        self.t = t",
        "def __init__(self, t: Transport | Queue):\n        self.t = t",
        "def __init__(self, t: Transport):\n        super().__init__(Queue(t))",
    ] {
        assert!(requests(body, PLAN, &[]).is_empty(), "{body}");
    }
}

#[test]
fn values_of_one_call_stay_together() {
    let list = "await self.t.request(method='GET', path='/list', service='b')";
    let found = requests(TYPED, &format!("{PLAN}\n        {list}"), &[]);
    assert_eq!(found, ["GET /list", "POST /plan"]);
}

#[test]
fn levels_and_methods() {
    let level = format!(
        "{TYPED}\n\n    async def send(self, path):\n        await self.t.request('b', POST, path)"
    );
    let run = "await self.send('/plan')\n        await self.send('/list')";
    assert_eq!(requests(&level, run, &[]), ["POST /list", "POST /plan"]);
    let unknown = "await self.t.request('b', x, '/plan')";
    assert!(requests(TYPED, unknown, &[]).is_empty());
}

#[test]
fn classes_with_one_method_name() {
    let other = TRANSPORT.replace("class Transport", "class Other");
    let other = other.replace("request(method,", "request('PUT',");
    let holder = "from a.other import Other\n\nclass Lists:\n    def __init__(self, t: Other):\n        self.t = t\n\n    async def go(self):\n        await self.t.request('b', 'GET', '/list')\n";
    let others = [("a/other.py", &other[..]), ("a/lists.py", holder)];
    let found = requests(TYPED, PLAN, &others);
    assert_eq!(found, ["POST /plan", "PUT /list"]);
}

#[test]
fn callers_in_tests() {
    let test = format!(
        "from a.base import Transport\n\nclass TestPlan:\n    {TYPED}\n\n    async def test_go(self):\n        {PLAN}\n"
    );
    let others = [("a/tests/test_plan.py", &test[..])];
    assert!(requests(TYPED, "pass", &others).is_empty());
}

#[test]
fn messages() {
    let bus = "class Bus:\n    def __init__(self):\n        self.producer = KafkaProducer()\n\n    def emit(self, topic):\n        self.producer.send(topic, 1)\n";
    let holder = "from a.bus import Bus\n\nclass Orders:\n    def __init__(self, bus: Bus):\n        self.bus = bus\n\n    def go(self):\n        self.bus.emit('orders')\n";
    let found = edges(&[("a/bus.py", bus), ("a/orders.py", holder)]);
    let mut known = found.iter().filter(|e| e.unresolved.is_empty());
    assert!(known.any(|e| e.destination == "orders"));
}

#[test]
fn unknown_callers_beside_known_ones() {
    let bus = "import requests\n\nclass Base:\n    def send(self, path=None):\n        pass\n\nclass Bus(Base):\n    def send(self, path=None):\n        requests.post(self.base + (path or '/plan'))\n";
    let holder = |name: &str, parameter: &str, call: &str| {
        format!(
            "from a.bus import Base, Bus\n\nclass {name}:\n    def __init__(self, {parameter}):\n        self.b = b\n\n    def go(self):\n        self.b.{call}\n"
        )
    };
    let typed = holder("Typed", "b: Bus", "send('/list')");
    for parameter in ["b", "b: Base"] {
        let open = holder("Open", parameter, "send()");
        let others = [
            ("a/bus.py", bus),
            ("a/typed.py", &typed[..]),
            ("a/open.py", &open[..]),
        ];
        let found = requests(TYPED, "pass", &others);
        assert_eq!(found, ["POST /list", "POST /plan"], "{open}");
    }
}
