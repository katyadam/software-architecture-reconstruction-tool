//! Environment lookups read what the service's own deployment sets (#140).

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use env_scraper::ScopedEnv;
use models::{ConfigurationData, configuration::ServiceDescription};
use synthesizer::{direct_imcg_build, direct_sdg_build, sdg::model::Sdg};

use super::helpers::write;

const PRODUCER: &str = "import os\nfrom confluent_kafka import Producer\n\n\ndef send():\n    topic = os.environ.get('TOPIC', 'dev')\n    Producer({}).produce(topic, 'x')\n";
const CONSUMER: &str = "import os\nfrom confluent_kafka import Consumer\n\nTOPIC = 'dev' if os.environ.get('TOPIC') is None else os.environ.get('TOPIC')\n\n\ndef listen():\n    c = Consumer({})\n    c.subscribe([TOPIC])\n";
const MAP: &str = "kind: ConfigMap\nmetadata: {name: cfg}\ndata: {a: a-topic, b: b-topic}\n";

/// Deployment `name` whose container reads `TOPIC` from `source`.
fn deploy(name: &str, image: &str, source: &str) -> String {
    format!(
        "kind: Deployment\nmetadata: {{name: {name}}}\nspec:\n  template:\n    spec:\n      containers:\n        - name: {name}\n          image: {image}\n          env:\n            - name: TOPIC\n              {source}\n"
    )
}

fn key(key: &str) -> String {
    format!("valueFrom: {{configMapKeyRef: {{name: cfg, key: {key}}}}}")
}

struct Run {
    topics: BTreeSet<(String, String)>,
    targets: BTreeSet<String>,
    sdg: Sdg,
}

impl Run {
    fn topics(&self) -> Vec<(&str, &str)> {
        let pairs = self.topics.iter();
        pairs.map(|(s, t)| (s.as_str(), t.as_str())).collect()
    }
}

/// Runs the tool on services `alpha`, `beta` and `gamma` under `src/`.
async fn run(files: &[(&str, &str)]) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, files);
    let service = |name: &str| ServiceDescription {
        java_analysis: None,
        name: name.to_string(),
        base_dir_path: root.join("src").join(name).to_string_lossy().to_string(),
        urls: vec![format!("http://{name}:80")],
    };
    let config = ConfigurationData {
        service_descriptions: ["alpha", "beta", "gamma"].map(service).to_vec(),
    };
    let mut external = HashMap::new();
    let scraped = ScopedEnv::scrape(root)
        .with_deployment(root, &config.service_descriptions)
        .layer_under(&mut external);
    let root = root.to_path_buf();
    let got = cli::get_all_code_elements(&root, &external, &scraped, &config, None, None)
        .await
        .unwrap();
    let topics = got.message_edges.iter().map(|edge| {
        let file = Path::new(&edge.file_path);
        let service = file.strip_prefix(root.join("src")).unwrap().iter().next();
        let service = service.unwrap().to_string_lossy().to_string();
        (service, edge.destination.clone())
    });
    let sdg = direct_sdg_build(&got, &config, &[]);
    direct_imcg_build(&got, &config, &sdg);
    Run {
        topics: topics.collect(),
        targets: got.restcalls.iter().map(|r| r.target_uri.clone()).collect(),
        sdg,
    }
}

/// `alpha` publishes, `beta` listens, with the manifests in `files`.
async fn pair(files: &[(&str, &str)]) -> Run {
    let mut all = vec![
        ("src/alpha/send.py", PRODUCER),
        ("src/beta/listen.py", CONSUMER),
    ];
    all.extend(files);
    run(&all).await
}

#[tokio::test]
async fn different_values_are_not_linked() {
    let got = pair(&[
        ("k/cfg.yaml", MAP),
        ("k/a.yaml", &deploy("alpha", "x", &key("a"))),
        ("k/b.yaml", &deploy("beta", "x", &key("b"))),
    ])
    .await;
    assert_eq!(got.topics(), [("alpha", "a-topic"), ("beta", "b-topic")]);
    assert!(got.sdg.message_connections.is_empty());
}

#[tokio::test]
async fn same_value_is_linked_by_its_name() {
    let got = pair(&[
        ("k/cfg.yaml", MAP),
        ("k/a.yaml", &deploy("alpha", "x", &key("a"))),
        ("k/b.yaml", &deploy("beta", "x", "value: a-topic")),
    ])
    .await;
    assert_eq!(got.topics(), [("alpha", "a-topic"), ("beta", "a-topic")]);
    assert_eq!(got.sdg.message_connections.len(), 1);
}

const OVERLAY: &str = "resources: [../base]\nconfigMapGenerator:\n  - {name: cfg, behavior: merge, literals: [b=OTHER, new=OTHER]}\n";

#[tokio::test]
async fn base_decides_before_overlays_and_a_conflict_stays_open() {
    let got = pair(&[
        (
            "k/base/kustomization.yaml",
            "resources: [cfg.yaml, a.yaml, b.yaml]",
        ),
        ("k/base/cfg.yaml", MAP),
        ("k/base/a.yaml", &deploy("alpha", "x", &key("new"))),
        ("k/base/b.yaml", &deploy("beta", "x", &key("b"))),
        (
            "k/dev/kustomization.yaml",
            &OVERLAY.replace("OTHER", "dev-topic"),
        ),
        (
            "k/prod/kustomization.yaml",
            &OVERLAY.replace("OTHER", "prod-topic"),
        ),
    ])
    .await;
    let [(_, alpha), beta] = got.topics()[..] else {
        panic!("{:?}", got.topics);
    };
    assert!(alpha.contains("environ") || alpha == "topic", "{alpha}");
    assert_eq!(beta, ("beta", "b-topic"));
}

#[tokio::test]
async fn ambiguous_owner_and_secret_give_no_value() {
    let secret = "valueFrom: {secretKeyRef: {name: s, key: t}}";
    let got = pair(&[
        ("k/a.yaml", &deploy("alpha", "gamma", "value: a-topic")),
        ("k/b.yaml", &deploy("beta", "x", secret)),
        (
            "k/s.yaml",
            "kind: Secret\nmetadata: {name: s}\nstringData: {t: hidden}\n",
        ),
    ])
    .await;
    // Nothing deploys `alpha` for certain: the default in its code holds.
    assert!(
        got.topics.contains(&("alpha".into(), "dev".into())),
        "{:?}",
        got.topics
    );
    // `beta` is set, the value is not known: no default, no secret.
    let beta = got.topics.iter().find(|(s, _)| s == "beta").unwrap();
    assert!(beta.1.contains("environ"), "{beta:?}");
}

#[tokio::test]
async fn constant_of_another_service_does_not_bring_its_value() {
    let alpha = "import os\nTOPIC = os.environ.get('TOPIC')\n";
    let beta = "from confluent_kafka import Producer\nfrom conf import TOPIC\n\n\ndef send():\n    Producer({}).produce(TOPIC, 'x')\n";
    let got = run(&[
        ("src/alpha/conf.py", alpha),
        ("src/beta/send.py", beta),
        ("k/a.yaml", &deploy("alpha", "x", "value: a-topic")),
    ])
    .await;
    assert!(
        got.topics.iter().all(|(_, topic)| topic != "a-topic"),
        "{:?}",
        got.topics
    );
}

#[tokio::test]
async fn example_file_replaces_no_default() {
    let got = pair(&[
        (".env.example", "TOPIC=example"),
        ("k/a.yaml", &deploy("alpha", "x", "value: a-topic")),
    ])
    .await;
    assert_eq!(got.topics(), [("alpha", "a-topic"), ("beta", "dev")]);

    // No default, or one that tells nothing.
    let default = "'dev' if os.environ.get('TOPIC') is None else ";
    for other in [
        "",
        &default.replace("dev", "tcp://127.0.0.1:80"),
        &default.replace("dev", "localhost"),
    ] {
        let code = CONSUMER.replace(default, other);
        let got = run(&[
            ("src/beta/listen.py", &code),
            (".env.example", "TOPIC=example"),
        ])
        .await;
        assert_eq!(got.topics(), [("beta", "example")], "{other}");
    }
}

#[tokio::test]
async fn container_launched_by_code_reads_the_launchers_value() {
    let job = "import os\nTOPIC = os.environ.get('TOPIC')\n\n\ndef job():\n    return {'containers': [{'env': [{'name': 'TOPIC', 'value': str(TOPIC)}]}]}\n";
    let got = run(&[
        ("src/alpha/job.py", job),
        ("src/beta/listen.py", CONSUMER),
        ("k/a.yaml", &deploy("alpha", "x", "value: jobs")),
    ])
    .await;
    assert_eq!(got.topics(), [("beta", "jobs")]);
}

/// A job given a plain constant; the shared module is read as each service runs it.
#[tokio::test]
async fn literal_for_a_launched_container_and_a_shared_module() {
    let job =
        "TOPIC = 'jobs'\n\n\ndef job():\n    return {'env': [{'name': 'TOPIC', 'value': TOPIC}]}\n";
    let conf = "import os\nHOST = os.environ.get('HOST', 'dev')\n";
    let call = "import os\nimport requests\nfrom shared.conf import HOST\n\n\ndef f():\n    requests.get(f'http://{HOST}/items')\n    requests.get(os.environ['FULL'])\n";
    let manifest = deploy("alpha", "x", "value: 'beta:80'").replace("TOPIC", "HOST")
        + "            - {name: FULL, value: 'http://beta:80/all'}\n";
    let got = run(&[
        ("src/alpha/job.py", job),
        ("src/alpha/call.py", call),
        ("src/shared/conf.py", conf),
        ("src/beta/listen.py", CONSUMER),
        ("k/a.yaml", &manifest),
    ])
    .await;
    assert_eq!(got.topics(), [("beta", "jobs")]);
    let want = ["http://beta:80/all", "http://beta:80/items"];
    assert_eq!(got.targets, BTreeSet::from(want.map(str::to_string)));
}

/// Go lookups reach the evaluation as bare names; "false" is true as a condition.
#[tokio::test]
async fn go_target_and_flag_from_the_deployment() {
    let go = "package main\n\nimport (\n\t\"net/http\"\n\t\"os\"\n)\n\nfunc f() {\n\thttp.Get(os.Getenv(\"HOST\") + \"/go\")\n}\n";
    let flag = "import os\nimport requests\n\n\ndef f():\n    url = 'http://b/0'\n    if os.getenv('HOST'):\n        url = 'http://b/2'\n    else:\n        url = 'http://b/1'\n    requests.get(url)\n";
    let deployed = |name: &str, value: &str| {
        deploy(name, "x", &format!("value: '{value}'")).replace("TOPIC", "HOST")
    };
    let got = run(&[
        ("src/alpha/main.go", go),
        ("src/beta/main.py", flag),
        ("k/a.yaml", &deployed("alpha", "http://beta:80")),
        ("k/b.yaml", &deployed("beta", "false")),
    ])
    .await;
    let want = ["http://b/1", "http://b/2", "http://beta:80/go"];
    assert_eq!(got.targets, BTreeSet::from(want.map(str::to_string)));
}

#[tokio::test]
async fn module_level_urllib_call_reaches_a_class_based_view() {
    let caller = "import os\nfrom urllib.request import Request, urlopen\n\n\ndef load():\n    host = os.environ.get('HOST')\n    return 1, host\n\n\nif True:\n    size, host = load()\n    url = 'http://' + host + '/items/'\n    request = Request(url, b'x')\n    urlopen(request)\n";
    let urls = "from django.urls import path\nfrom views import Items\n\nurlpatterns = [path('items/', Items.as_view())]\n";
    let views = "from rest_framework import generics\n\n\nclass Items(generics.ListCreateAPIView):\n    \"\"\"Items\"\"\"\n    queryset = 1\n";
    let manifest = deploy("alpha", "x", "value: t").replace("TOPIC", "HOST");
    let got = run(&[
        ("src/alpha/main.py", caller),
        ("src/beta/urls.py", urls),
        ("src/beta/views.py", views),
        (
            "k/a.yaml",
            &manifest.replace("value: t", "value: 'beta:80'"),
        ),
    ])
    .await;
    assert_eq!(
        got.targets,
        BTreeSet::from(["http://beta:80/items/".to_string()])
    );
    let [link] = &got.sdg.connections[..] else {
        panic!("{:?}", got.sdg.connections);
    };
    assert_eq!(
        (link.source_id.as_str(), link.target_id.as_str()),
        ("alpha", "beta")
    );
}

/// Each link as `source -> target`, and whether it is unresolved.
fn links(sdg: &Sdg) -> Vec<(String, bool)> {
    let links = sdg.message_connections.iter().flat_map(|c| {
        let name = format!("{} -> {}", c.source_id, c.target_id);
        c.messages.iter().map(move |m| (name.clone(), m.unresolved))
    });
    links.collect()
}

const SEND: &str = "import os\nfrom confluent_kafka import Producer\n\n\ndef send():\n    Producer({}).produce(os.environ.get('TOPIC'), 'x')\n";
const LISTEN: &str = "import os\nfrom confluent_kafka import Consumer\n\n\ndef listen():\n    c = Consumer({})\n    c.subscribe([os.environ.get('TOPIC')])\n";

/// Two services that read the same variable name may get different values (#173).
#[tokio::test]
async fn same_variable_without_a_value_is_an_unresolved_link() {
    let mut got = run(&[("src/alpha/send.py", SEND), ("src/beta/listen.py", LISTEN)]).await;
    assert_eq!(links(&got.sdg), [("alpha -> beta".to_string(), true)]);
    cli::drop_unresolved_messages(&mut got.sdg);
    assert!(got.sdg.message_connections.is_empty());
}

/// Both services read the one constant of a shared module, whatever its value is.
#[tokio::test]
async fn shared_definition_without_a_value_is_a_link() {
    let shared = |code: &str| {
        code.replace("import os", "from shared.conf import TOPIC")
            .replace("os.environ.get('TOPIC')", "TOPIC")
    };
    let mut got = run(&[
        (
            "src/shared/conf.py",
            "import os\nTOPIC = os.environ.get('TOPIC')\n",
        ),
        ("src/alpha/send.py", &shared(SEND)),
        ("src/beta/listen.py", &shared(LISTEN)),
        ("src/gamma/listen.py", LISTEN),
    ])
    .await;
    cli::drop_unresolved_messages(&mut got.sdg);
    assert_eq!(links(&got.sdg), [("alpha -> beta".to_string(), false)]);
}

const PUBLISH: &str = "package main\n\nimport (\n\t\"os\"\n\n\tamqp \"github.com/rabbitmq/amqp091-go\"\n)\n\nfunc send(ch *amqp.Channel) {\n\tch.Publish(EXCHANGE, KEY, false, false, amqp.Publishing{})\n}\n";
const BIND: &str = "package main\n\nimport (\n\t\"os\"\n\n\tamqp \"github.com/rabbitmq/amqp091-go\"\n)\n\nfunc listen(ch *amqp.Channel) {\n\tch.QueueBind(QUEUE, KEY, EXCHANGE, false, nil)\n\tch.Consume(QUEUE, \"\", true, false, false, false, nil)\n}\n";

/// A dead-letter setup, with each part known or read from a variable.
#[tokio::test]
async fn exchange_and_routing_key_must_both_be_known() {
    for unknown in ["", "KEY", "EXCHANGE", "QUEUE"] {
        let with = |code: &str| {
            ["KEY", "EXCHANGE", "QUEUE"]
                .iter()
                .fold(code.to_string(), |code, name| {
                    let value = match *name == unknown {
                        true => format!("os.Getenv(\"{}\")", name.to_lowercase()),
                        false => format!("\"dead.{}\"", name.to_lowercase()),
                    };
                    code.replace(name, &value)
                })
        };
        let got = run(&[
            ("src/alpha/main.go", &with(PUBLISH)),
            ("src/beta/main.go", &with(BIND)),
        ])
        .await;
        // `beta` binds the queue itself, so its name does not matter.
        let unresolved = ["KEY", "EXCHANGE"].contains(&unknown);
        let want = ("alpha -> beta".to_string(), unresolved);
        assert_eq!(links(&got.sdg), [want], "{unknown}");
    }
}

#[tokio::test]
async fn unknown_queue_is_an_unresolved_link() {
    let send = "import os\nimport pika\n\n\ndef send(channel):\n    channel.basic_publish(exchange='', routing_key=QUEUE, body='x')\n";
    let listen = "import os\nimport pika\n\n\ndef listen(channel):\n    channel.basic_consume(queue=QUEUE, on_message_callback=print)\n";
    for (value, unresolved) in [("os.environ.get('Q')", true), ("'jobs'", false)] {
        let with = |code: &str| code.replace("QUEUE", value);
        let got = run(&[
            ("src/alpha/send.py", &with(send)),
            ("src/beta/listen.py", &with(listen)),
        ])
        .await;
        assert_eq!(links(&got.sdg), [("alpha -> beta".to_string(), unresolved)]);
    }
}

/// Whether a text is a value depends on its own declaration.
#[tokio::test]
async fn own_constant_is_a_value_and_an_open_f_string_is_not() {
    let own = |code: &str, value: &str| {
        let global = format!("import os\n\nPREFIX = os.environ.get('PREFIX')\nTOPIC = {value}\n");
        code.replacen("import os\n", &global, 1)
            .replace("os.environ.get('TOPIC')", "TOPIC")
    };
    for (value, unresolved) in [("'orders'", false), ("f\"{PREFIX}.orders\"", true)] {
        let got = run(&[
            ("src/alpha/send.py", &own(SEND, value)),
            ("src/beta/listen.py", &own(LISTEN, value)),
            ("src/gamma/other.py", "router = orders\n"),
        ])
        .await;
        let want = ("alpha -> beta".to_string(), unresolved);
        assert_eq!(links(&got.sdg), [want], "{value}");
    }
}

/// One shared class: a concatenation is its value, an open placeholder its declaration.
#[tokio::test]
async fn java_expressions_over_a_shared_class_are_links() {
    let shared = "package shared;\n\npublic class Topics {\n    public static final String PREFIX = \"shop\";\n    public static final String OPEN = \"${orders.queue}\";\n}\n";
    for queue in ["Topics.PREFIX + \".orders\"", "Topics.OPEN"] {
        let main = |body: &str| {
            format!("package s;\n\nimport shared.Topics;\n\nclass Main {{\n    {body}\n}}\n")
        };
        let send = format!("void send() {{ rabbitTemplate.convertAndSend({queue}, \"x\"); }}");
        let listen = format!("@RabbitListener(queues = {queue})\n    void on(String m) {{}}");
        let got = run(&[
            ("src/shared/Topics.java", shared),
            ("src/alpha/Main.java", &main(&send)),
            ("src/beta/Main.java", &main(&listen)),
        ])
        .await;
        let want = ("alpha -> beta".to_string(), false);
        assert_eq!(links(&got.sdg), [want], "{queue}");
    }
}

/// A parameter is not the constant of the same name.
#[tokio::test]
async fn java_parameter_hides_the_constant() {
    let send = "package a;\n\nclass Send {\n    static final String queue = \"jobs\";\n    RabbitTemplate rabbitTemplate;\n\n    void send(PARAMETER) {\n        rabbitTemplate.convertAndSend(queue, \"x\");\n    }\n}\n";
    let listen = "package b;\n\nclass Listen {\n    @RabbitListener(queues = \"jobs\")\n    void on(String m) {}\n}\n";
    for (parameter, linked) in [("", true), ("String queue", false)] {
        let got = run(&[
            ("src/alpha/Send.java", &send.replace("PARAMETER", parameter)),
            ("src/beta/Listen.java", listen),
        ])
        .await;
        assert_eq!(!links(&got.sdg).is_empty(), linked, "{parameter}");
    }
}

/// The value of a constant with a similar name still links, but the edge says so.
#[tokio::test]
async fn similar_name_is_a_marked_guess() {
    let listen = "from confluent_kafka import Consumer\n\n\nclass Listener:\n    def __init__(self, topic):\n        self.topic = topic\n\n    def run(self):\n        c = Consumer({})\n        c.subscribe([self.topic])\n";
    let got = run(&[
        (
            "src/alpha/send.py",
            &SEND.replace("os.environ.get('TOPIC')", "'control'"),
        ),
        ("src/beta/listen.py", listen),
        ("src/beta/conf.py", "CONTROL_TOPIC = 'control'\n"),
    ])
    .await;
    assert_eq!(links(&got.sdg), [("alpha -> beta".to_string(), false)]);
    let request = &got.sdg.message_connections[0].messages[0];
    assert!(request.producer.unresolved.is_empty());
    assert!(request.consumer.unresolved[0].guess);
}

/// Constants with one name in two services: their values decide.
#[tokio::test]
async fn constants_of_the_same_name_link_by_value() {
    let go = |body: &str| {
        format!(
            "package main\n\nimport (\n\t\"SERVICE/names\"\n\n\tamqp \"github.com/rabbitmq/amqp091-go\"\n)\n\nfunc run(ch *amqp.Channel) {{\n\t{body}\n}}\n"
        )
    };
    let send = go("ch.Publish(\"\", names.Queue, false, false, nil)");
    let listen = go("ch.Consume(names.Queue, \"\", true, false, false, false, nil)");
    let java = |body: &str| format!("package s;\n\nclass Main {{\n    {body}\n}}\n");
    let java_send = java("void send() { rabbitTemplate.convertAndSend(Queues.queue, \"x\"); }");
    let java_listen = java("@RabbitListener(queues = Queues.queue)\n    void on(String m) {}");
    for (beta, linked) in [("jobs", true), ("mail", false)] {
        let names = |value: &str| format!("package names\n\nconst Queue = \"{value}\"\n");
        let queues = |value: &str| {
            format!(
                "package s;\n\nclass Queues {{\n    static final String queue = \"{value}\";\n}}\n"
            )
        };
        let go = run(&[
            ("src/alpha/go.mod", "module alpha\n"),
            ("src/alpha/main.go", &send.replace("SERVICE", "alpha")),
            ("src/alpha/names/n.go", &names("jobs")),
            ("src/beta/go.mod", "module beta\n"),
            ("src/beta/main.go", &listen.replace("SERVICE", "beta")),
            ("src/beta/names/n.go", &names(beta)),
        ])
        .await;
        let java = run(&[
            ("src/alpha/s/Main.java", &java_send),
            ("src/alpha/s/Queues.java", &queues("jobs")),
            ("src/beta/s/Main.java", &java_listen),
            ("src/beta/s/Queues.java", &queues(beta)),
        ])
        .await;
        for (language, got) in [("go", go), ("java", java)] {
            let links = got.sdg.message_connections.len();
            assert_eq!(links == 1, linked, "{language}: {beta}");
        }
    }
}

/// A constant without a known value is a hole in a URL, like the lookup itself (#327).
#[tokio::test]
async fn constant_without_a_value_is_an_unknown_base() {
    let call = |value: &str, body: &str| {
        format!(
            "import os\nimport requests\n\nDEF = 'http://beta:80'\nB = {value}\n\n\ndef get(url):\n    requests.get(url)\n\n\ndef f():\n    {body}\n"
        )
    };
    let hole = "{os.environ['BASE']}/items";
    let known = "http://beta:80/items";
    let deployed = deploy("alpha", "x", "value: 'http://beta:80'").replace("TOPIC", "BASE");
    let lookup = "os.environ['BASE']";
    let plus = "requests.get(B + '/items')";
    for (value, body, manifest, expected) in [
        (lookup, plus, "", hole),
        (lookup, "requests.get(f'{B}/items')", "", hole),
        (lookup, "get(B + '/items')", "", hole),
        (
            lookup,
            "requests.get(f'http://{B}/items')",
            "",
            "http://{os.environ['BASE']}/items",
        ),
        ("os.getenv('BASE')", plus, "", "{os.getenv('BASE')}/items"),
        // Known text beside it stays, also in a variable.
        (
            lookup,
            "u = B + '/v9'\n    requests.get(f'{u}/items')",
            "",
            "{os.environ['BASE']}/v9/items",
        ),
        (
            lookup,
            "u = DEF + '/items?k=' + B\n    requests.get(u)",
            "",
            "http://beta:80/items?k={os.environ['BASE']}",
        ),
        (
            lookup,
            "b = B or None\n    requests.get(b + '/items')",
            "",
            hole,
        ),
        // A known alternative counts alone.
        (
            lookup,
            "if B:\n        b = B\n    else:\n        b = DEF\n    u = b + '/items'\n    requests.get(u)",
            "",
            known,
        ),
        (
            lookup,
            "b = B or DEF\n    requests.get(b + '/items')",
            "",
            known,
        ),
        (lookup, plus, deployed.as_str(), known),
        (
            "os.getenv('BASE', 'http://no:80')",
            plus,
            deployed.as_str(),
            known,
        ),
        // The name of a default is no literal, but the base is not unknown.
        (
            "os.getenv('BASE', DEF)",
            plus,
            "",
            "os.getenv('BASE', DEF)/items",
        ),
    ] {
        let code = call(value, body);
        let mut files = vec![("src/alpha/call.py", code.as_str())];
        if !manifest.is_empty() {
            files.push(("k/a.yaml", manifest));
        }
        let got = run(&files).await;
        // `get` without a caller.
        let targets = got.targets.iter().filter(|target| *target != "url");
        assert_eq!(targets.collect::<Vec<_>>(), [expected], "{value}, {body}");
    }
}

/// Branches with paths of their own are no alternatives for one call: both count (#327).
#[tokio::test]
async fn unknown_base_with_a_path_of_its_own_stays() {
    for base in ["B", "os.environ['BASE']"] {
        let code = format!(
            "import os\nimport requests\n\nB = os.environ['BASE']\n\n\ndef f(c):\n    if c:\n        b = {base}\n        u = f'{{b}}/orders'\n    else:\n        b = 'http://beta:80'\n        u = f'{{b}}/items'\n    requests.get(u)\n"
        );
        let got = run(&[("src/alpha/call.py", &code)]).await;
        let known = "http://beta:80/items".to_string();
        assert!(got.targets.contains(&known), "{base}: {:?}", got.targets);
        if base == "B" {
            let unknown = "{os.environ['BASE']}/orders".to_string();
            assert_eq!(got.targets, BTreeSet::from([known, unknown]));
        }
    }
}
