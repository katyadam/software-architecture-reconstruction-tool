use models::{MessageRole, ir::project::TypedFileRecord};
use python_extractor::extraction::{
    message_edges::kafka::receivers::drop_foreign,
    parse::{extract_syntactic, identify},
};

/// The topics that `r/a/m.py` reaches, next to `others`.
fn topics(code: &str, others: &[(&str, &str)]) -> Vec<String> {
    let files = [("r/a/m.py", code)];
    let files = files.iter().chain(others).map(|(path, code)| {
        let mut file: TypedFileRecord = extract_syntactic(code, path).unwrap().into();
        identify(&mut file);
        file
    });
    let mut files: Vec<_> = files.collect();
    drop_foreign(&mut files);
    let edges = files[0].raw_message_edges.iter();
    let edges = edges.filter(|e| matches!(e.role, MessageRole::Producer | MessageRole::Consumer));
    edges.map(|edge| edge.destination.clone()).collect()
}

#[test]
fn objects_of_other_libraries_reach_no_topic() {
    let cases = [
        "import socket\ns = socket.socket()\ns.send('t', v)\n",
        "import socket\ndef go():\n    s = socket.socket(socket.AF_INET)\n    s.send('t', v)\n",
        "import websockets\nasync def go(u):\n    async with websockets.connect(u) as ws:\n        await ws.send('t')\n",
        "from websocket import create_connection as c\nws = c(URL)\ndef go():\n    ws.send('t')\n",
        "import redis\nr = redis.Redis(host='h', decode_responses=True)\np = r.pubsub()\np.subscribe('t')\n",
        "from multiprocessing import Pipe\na, b = Pipe()\nb.send('t')\n",
        "import paho.mqtt.client as mqtt\nclass C:\n    def __init__(self):\n        self.c = mqtt.Client()\n    def go(self):\n        self.c.subscribe('t')\n",
        "import zmq\nclass C:\n    s = None\n    def __init__(self):\n        self.s = zmq.Context().socket(zmq.PUB)\n    def go(self):\n        self.s.send('t')\n",
        "from django.dispatch import Signal\npaid = Signal()\npaid.send('t')\n",
        "from django.db.models.signals import post_save\npost_save.send('t')\n",
        "from django.db.models import signals\nsignals.post_save.send('t')\n",
        "import aiosmtplib\nasync def go(m):\n    await aiosmtplib.send('t')\n",
        "from channels.generic.websocket import WebsocketConsumer\nclass C(WebsocketConsumer):\n    def go(self):\n        self.send('t')\n        super().send('t')\n",
        "from redis import Redis\ndef go(r: 'Redis | None' = None):\n    r.subscribe('t')\n",
        "from typing import Optional\nimport redis\nclass C:\n    def __init__(self, r: Optional[redis.Redis]):\n        self.r = r\n    def go(self):\n        self.r.subscribe('t')\n",
        "import socket\ndef go():\n    s = None\n    try:\n        s = socket.socket()\n    except OSError:\n        s = None\n    s.send('t')\n",
        "import socket\ndef go():\n    s = socket.socket()\n    def inner():\n        s.send('t')\n    inner()\n",
        "from .net import s\ns.send('t')\n",
        "import dramatiq\n@dramatiq.actor\ndef work(v):\n    pass\ndef go():\n    work.send('t')\n",
        "from .net import work\ndef go():\n    work.send('t')\n",
    ];
    let net = [(
        "r/a/net.py",
        "import socket\ns = socket.socket()\n@actor\ndef work(v):\n    pass\n",
    )];
    for code in cases {
        assert!(topics(code, &net).is_empty(), "{code}");
    }
}

#[test]
fn clients_and_unknown_objects_reach_it() {
    let cases = [
        // Known clients.
        "from kafka import KafkaProducer\np = KafkaProducer()\np.send('t', v)\n",
        "import confluent_kafka as ck\np = ck.Producer({})\np.produce('t', v)\n",
        "from faststream.rabbit import RabbitBroker\nb = RabbitBroker()\n@b.subscriber('t')\ndef on(m):\n    pass\n",
        "import faust\napp = faust.App('x')\nt = app.topic('t')\n",
        "from aiokafka import AIOKafkaProducer\nasync def go():\n    async with AIOKafkaProducer() as p:\n        await p.send('t')\n",
        "try:\n    from kafka import KafkaProducer as P\nexcept ImportError:\n    from fake import P\np = P()\np.send('t')\n",
        "from kafka import KafkaProducer\ndef go(p: 'KafkaProducer'):\n    p.send('t')\n",
        "from typing import Optional\nfrom .kaf import Bus\ndef go(p: Optional[Bus]):\n    p.send('t')\n",
        "import lib\nfrom kafka import KafkaProducer\np: KafkaProducer = lib.make()\np.send('t')\n",
        // From elsewhere.
        "def go(p):\n    p.send('t')\n",
        "class C:\n    def __init__(self, p):\n        self.p = p\n    def go(self):\n        self.p.send('t')\n",
        "from base import Base\nclass C(Base):\n    def go(self):\n        self.p.send('t')\n        \n",
        "from .kaf import p\np.send('t')\n",
        "from .kaf import make\nmake().send('t')\n",
        "from ..gone import p\np.send('t')\n",
        "clients = {}\nclients['p'].send('t')\n",
        "def go(ps):\n    for p in ps:\n        p.send('t')\n",
        // Through a library.
        "from fastapi import FastAPI\napp = FastAPI()\napp.state.p.send('t')\n",
        "from flask import current_app\ncurrent_app.bus.send('t')\n",
        "from fastapi import Depends\nfrom .kaf import make\ndef go(p=Depends(make)):\n    p.send('t')\n",
        "from werkzeug.local import LocalProxy\nfrom .kaf import make\np = LocalProxy(make)\np.send('t')\n",
        "import asyncio\nfrom .kaf import make\np = asyncio.run(make())\np.send('t')\n",
        "from queue import Queue\nq = Queue()\nq.get().send('t')\n",
        "import inject\nfrom kafka import KafkaProducer\np = inject.instance(KafkaProducer)\np.send('t')\n",
        "from wrapt import ObjectProxy\np = ObjectProxy(lambda: make())\np.send('t')\n",
        "from contextlib import closing\nfrom kafka import KafkaProducer\np = KafkaProducer()\ndef go():\n    with closing(p) as q:\n        q.send('t')\n",
        "from contextlib import closing\nfrom kafka import KafkaProducer\nclass C:\n    def __init__(self):\n        self.p = KafkaProducer()\n    def go(self):\n        with closing(self.p) as q:\n            q.send('t')\n",
        "import random\nfrom .kaf import BUSES\nrandom.choice(BUSES).send('t')\n",
        "from dataclasses import dataclass, field\n@dataclass\nclass C:\n    p: Bus = field(default=None)\n    def go(self):\n        self.p.send('t')\n",
        "import asyncio\nclass C:\n    async def go(self):\n        p = await asyncio.to_thread(self.connect)\n        p.send('t')\n    def connect(self):\n        return 1\n",
        "from lazy import Proxy\nfrom . import kaf\np = Proxy(kaf.make)\np.send('t')\n",
        "from django.conf import settings\nsettings.BUS.send('t')\n",
        "import punq\nbus = punq.Container().resolve('bus')\nbus.send('t')\n",
        "from kstreams import create_engine\ne = create_engine(title='x')\ne.send('t')\n",
        "import socket\nfrom threading import Thread\ndef go(p):\n    p.send('t')\ngo(socket.socket())\nThread(target=go, args=(x,))\n",
        "import socket\nclass A:\n    def __init__(self):\n        self.c = socket.socket()\n    def go(self):\n        self.c.send('t')\nclass B(A):\n    def __init__(self):\n        self.c = x\n",
        "def bus():\n    pass\ndef outer(bus):\n    def inner():\n        bus.send('t')\n    inner()\n",
        "from werkzeug.local import LocalProxy\nfrom kafka import KafkaProducer\n@LocalProxy\ndef bus():\n    return KafkaProducer()\nbus.send('t')\n",
        "def bus():\n    pass\ndef up(x):\n    global bus\n    bus = x\ndef go():\n    bus.send('t')\n",
        "import socket\ndef a():\n    c = socket.socket()\n    def on(m):\n        c.send('t', m)\ndef b(x):\n    c = x\n    def on(m):\n        c.send('t', m)\n",
        "import redis\nclass A:\n    def up(self):\n        self.c = x\nclass B:\n    def __init__(self):\n        self.c = redis.Redis()\n    def up(self):\n        self.c = x\n    def go(self):\n        self.c.send('t')\n",
        "from threading import Thread\nclass W(Thread):\n    def __init__(self, p):\n        self.send = p.send\n    def run(self):\n        self.send('t')\n",
        "from .kaf import Base\nimport socket\nclass B(Base):\n    def fall(self):\n        self.c = socket.socket()\n    def go(self):\n        self.c.send('t')\n",
        "import socket\nclass A:\n    def __init__(self):\n        self.c = socket.socket()\n    def go(self):\n        self.c.send('t')\nclass B(A):\n    pass\nclass C(B):\n    def __init__(self):\n        self.c = x\n",
        "from werkzeug.local import LocalProxy\n@LocalProxy\ndef bus():\n    return make()\nbus.send('t')\n",
        "from django.utils.module_loading import import_string\nb = import_string('app.bus')\nb.send('t')\n",
        "from contextlib import closing\ndef go(p):\n    with closing(p) as q:\n        q.send('t')\n",
        "from lazy import Proxy\nfrom .pkg import make\np = Proxy(make)\np.send('t')\n",
        "import messaging\nmessaging.KafkaConsumer('t')\n",
        "from typing import TypeVar\nT = TypeVar('T')\ndef go(p: T):\n    p.send('t')\n",
        "from lagom import Container\nfrom .kaf import Bus\nb: Bus = Container().build('bus')\nb.send('t')\n",
        "from . import kaf\nimport socket\nclass Base(kaf.Base):\n    def fall(self):\n        self.c = socket.socket()\n    def go(self):\n        self.c.send('t')\n",
        // More than one value.
        "import socket\nfrom kafka import KafkaProducer\ndef go(x):\n    p = socket.socket()\n    if x:\n        p = KafkaProducer()\n    p.send('t')\n",
        "import socket\np = socket.socket()\ndef set(x):\n    global p\n    p = x\ndef go():\n    p.send('t')\n",
        "import socket\ndef go(p):\n    p.send('t')\ngo(socket.socket())\ngo(other)\n",
        "from outside import T\ndef send(p, v):\n    p.send('t', v)\ndef go(q):\n    q.send(T, 1)\n",
        // A wrapper of the project.
        "class Bus:\n    def send(self, t, v=None):\n        self.p.send(t, v)\nbus = Bus()\nbus.send('t')\n",
    ];
    let files = [
        (
            "r/a/kaf.py",
            "from kafka import KafkaProducer\np = KafkaProducer()\ndef make():\n    return p\nclass Bus:\n    pass\nBUSES = [p]\nclass Base:\n    def __init__(self):\n        self.c = p\n",
        ),
        ("r/a/pkg/__init__.py", "from ..kaf import *\n"),
        ("r/a/flask_app.py", "app.bus = 1\n"),
    ];
    for code in cases {
        assert!(topics(code, &files).iter().any(|t| t == "'t'"), "{code}");
    }
}
