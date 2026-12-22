use super::*;

const MAP: &str =
    "kind: ConfigMap\nmetadata: {name: cfg}\ndata:\n  a.topic: from-a\n  b.topic: from-b\n";

fn service(name: &str, dir: &str) -> ServiceDescription {
    ServiceDescription {
        name: name.into(),
        base_dir_path: dir.into(),
        ..Default::default()
    }
}

fn workload(name: &str, container: &str, image: &str, env: &str) -> String {
    format!(
        "kind: Deployment\nmetadata: {{name: {name}}}\nspec:\n  template:\n    spec:\n      containers:\n        - name: {container}\n          image: {image}\n{env}"
    )
}

fn env_key(key: &str) -> String {
    format!(
        "          env:\n            - name: TOPIC\n              valueFrom: {{configMapKeyRef: {{name: cfg, key: {key}}}}}\n"
    )
}

fn deployment(files: &[(&str, String)]) -> Deployment {
    let mut manifests = Manifests::default();
    for (path, text) in files {
        manifests.read(Path::new(path), text);
    }
    let services = [
        service("alpha", "p/src/alpha_dir"),
        service("beta", "p/src/beta"),
    ];
    Deployment::of(&manifests, &services)
}

fn topic(d: &Deployment, file: &str) -> Option<Deployed> {
    d.of_file(file)
        .find(|(name, _)| *name == "TOPIC")
        .map(|(_, v)| v.clone())
}

fn value(v: &str) -> Option<Deployed> {
    Some(Deployed::Value(v.into()))
}

const A: &str = "p/src/alpha_dir/x/s.py";
const B: &str = "p/src/beta/s.py";

#[test]
fn each_service_reads_its_own_key() {
    let d = deployment(&[
        ("k/base/cfg.yaml", MAP.into()),
        (
            "k/base/a.yaml",
            workload("alpha", "main", "r:5000/t/x:v1", &env_key("a.topic")),
        ),
        (
            "k/base/b.yaml",
            workload("w", "main", "r:5000/t/beta:v1", &env_key("b.topic")),
        ),
    ]);
    assert_eq!(topic(&d, A), value("from-a"));
    assert_eq!(topic(&d, B), value("from-b"));
    assert_eq!(topic(&d, "p/src/beta2/s.py"), None);
}

#[test]
fn ambiguous_owner_and_longer_names_give_nothing() {
    let d = deployment(&[
        ("k/cfg.yaml", MAP.into()),
        (
            "k/a.yaml",
            workload("w", "alpha", "beta", &env_key("a.topic")),
        ),
        (
            "k/b.yaml",
            workload("w", "team-alpha", "x", &env_key("a.topic")),
        ),
    ]);
    assert!(!d.has_manifest(0) && !d.has_manifest(1));
}

fn overlay(value: &str) -> String {
    format!(
        "resources: [../base]\nconfigMapGenerator:\n  - name: cfg\n    behavior: merge\n    literals: ['new.topic={value}', a.topic=other]\n"
    )
}

#[test]
fn base_decides_and_overlays_must_agree() {
    let read = |key: &str, second: &str| {
        let d = deployment(&[
            (
                "k/base/kustomization.yaml",
                "resources: [res/a.yaml, res/cfg.yaml]".into(),
            ),
            ("k/base/res/cfg.yaml", MAP.into()),
            (
                "k/base/res/a.yaml",
                workload("alpha", "alpha", "x", &env_key(key)),
            ),
            ("k/dev/kustomization.yaml", overlay("dev")),
            ("k/prod/kustomization.yaml", overlay(second)),
            // Another tree with the same map name.
            (
                "z/kustomization.yaml",
                "configMapGenerator: [{name: cfg, literals: [new.topic=z]}]".into(),
            ),
        ]);
        topic(&d, A)
    };
    assert_eq!(read("a.topic", "prod"), value("from-a"));
    assert_eq!(read("new.topic", "dev"), value("dev"));
    assert_eq!(read("new.topic", "prod"), Some(Deployed::Unknown));
    assert_eq!(read("missing", "dev"), Some(Deployed::Unknown));
}

#[test]
fn base_generator_decides_and_patched_maps_are_overlays() {
    let generator =
        "resources: [a.yaml]\nconfigMapGenerator: [{name: cfg, literals: [new.topic=base]}]";
    let patch = "kind: ConfigMap\nmetadata: {name: cfg}\ndata: {a.topic: patched}\n";
    let read = |key: &str| {
        let d = deployment(&[
            ("k/cfg.yaml", MAP.into()),
            ("k/a.yaml", workload("alpha", "alpha", "x", &env_key(key))),
            ("k/kustomization.yaml", generator.into()),
            ("k/prod/Kustomization", "resources: [..]\npatches: [{path: p.yaml}]\nconfigMapGenerator: [{name: cfg, literals: [new.topic=prod]}]".into()),
            ("k/prod/p.yaml", patch.into()),
        ]);
        topic(&d, A)
    };
    assert_eq!(read("new.topic"), value("base"));
    assert_eq!(read("a.topic"), value("from-a"));
}

#[test]
fn patched_sidecar_is_not_the_service() {
    let env = "          env: [{name: TOPIC, value: proxy}]\n";
    let d = deployment(&[
        ("k/kustomization.yaml", "patches: [{path: p.yaml}]".into()),
        ("k/p.yaml", workload("alpha", "proxy", "envoy", env)),
    ]);
    assert_eq!(topic(&d, A), None);
}

#[test]
fn directory_name_of_several_services_is_no_key() {
    let mut manifests = Manifests::default();
    let env = "          env: [{name: TOPIC, value: t}]\n";
    manifests.read(
        Path::new("a.yaml"),
        &workload("w", "app", "r/orders:1", env),
    );
    let d = Deployment::of(
        &manifests,
        &[
            service("orders", "orders/app"),
            service("users", "users/app"),
        ],
    );
    assert_eq!(topic(&d, "orders/app/s.py"), value("t"));
    assert_eq!(topic(&d, "users/app/s.py"), None);
}

#[test]
fn map_of_another_tree_is_not_read() {
    let d = deployment(&[
        (
            "one/a.yaml",
            workload("alpha", "alpha", "x", &env_key("a.topic")),
        ),
        ("two/cfg.yaml", MAP.into()),
    ]);
    assert_eq!(topic(&d, A), Some(Deployed::Unknown));
}

#[test]
fn env_from_with_prefix_and_env_on_top() {
    let map = "kind: ConfigMap\nmetadata: {name: cfg}\ndata: {TOPIC: low, HOST: h}\n";
    let env = "          envFrom:\n            - configMapRef: {name: cfg}\n            - {prefix: P_, configMapRef: {name: cfg}}\n          env: [{name: TOPIC, value: high}]\n";
    let d = deployment(&[
        ("k/cfg.yaml", map.into()),
        ("k/a.yaml", workload("alpha", "alpha", "x", env)),
    ]);
    let all: Vec<_> = d.of_file(A).map(|(k, v)| (k.as_str(), v.clone())).collect();
    let v = |s: &str| Deployed::Value(s.into());
    assert_eq!(
        all,
        [
            ("HOST", v("h")),
            ("P_HOST", v("h")),
            ("P_TOPIC", v("low")),
            ("TOPIC", v("high"))
        ]
    );
}

#[test]
fn secrets_keep_their_name_only() {
    let env = "          env: [{name: TOPIC, valueFrom: {secretKeyRef: {name: s, key: t}}}]\n";
    let secret = "---\nkind: Secret\nmetadata: {name: s}\nstringData: {t: hidden}\n";
    let d = deployment(&[("k/a.yaml", workload("alpha", "alpha", "x", env) + secret)]);
    assert_eq!(topic(&d, A), Some(Deployed::Secret));
    assert!(!format!("{d:?}").contains("hidden"));
}

#[test]
fn different_workloads_of_one_service_and_templates_are_unknown() {
    let env = |v: &str| format!("          env: [{{name: TOPIC, value: '{v}'}}]\n");
    let read = |x: &str, y: &str| {
        let d = deployment(&[
            ("dev/a.yaml", workload("alpha", "alpha", "x", &env(x))),
            ("prod/a.yaml", workload("alpha", "alpha", "x", &env(y))),
        ]);
        topic(&d, A)
    };
    assert_eq!(read("t", "t"), value("t"));
    assert_eq!(read("t", "u"), Some(Deployed::Unknown));
    assert_eq!(read("$(HOST)", "$(HOST)"), Some(Deployed::Unknown));
}
