//! Attribution of shared code on real file trees: which services own a file
//! that lies under no base directory.

use std::fs;

use extractor_runtime::attribution::attribute;
use extractor_runtime::pipeline::{build_project_ir, collect_files, collect_syntactic_records};
use models::configuration::ServiceDescription;

/// Writes `files`, then gives the owners of `file`. Services: `(name, base directory)`.
fn owners(files: &[(&str, &str)], services: &[(&str, &str)], file: &str) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    for (path, code) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, code).unwrap();
    }
    let services: Vec<ServiceDescription> = services
        .iter()
        .map(|(name, base)| ServiceDescription {
            name: name.to_string(),
            base_dir_path: dir.path().join(base).to_string_lossy().into_owned(),
            ..Default::default()
        })
        .collect();
    let paths = collect_files(dir.path()).unwrap();
    let project = build_project_ir(collect_syntactic_records(paths, false).unwrap());
    let file = dir.path().join(file).to_string_lossy().into_owned();
    attribute(&project, &services)
        .services_of(&file, &services)
        .iter()
        .map(|sd| sd.name.clone())
        .collect()
}

/// `cmd/<svc>` services: transitive, generated, blank and aliased imports.
#[test]
fn go_cmd_layout() {
    let files = [
        ("go.mod", "module example.com/coffee\n"),
        (
            "cmd/counter/main.go",
            "package main\n\nimport (\n\t_ \"example.com/coffee/pkg/driver\"\n\t\"example.com/coffee/internal/counter/app\"\n)\n",
        ),
        (
            "cmd/web/main.go",
            "package main\n\nimport \"example.com/coffee/cmd/counter/config\"\n",
        ),
        (
            "cmd/counter/config/config.go",
            "package config\n\nimport \"example.com/coffee/pkg/driver\"\n",
        ),
        ("internal/counter/app/app.go", "package app\n"),
        (
            "internal/counter/app/wire_gen.go",
            "package app\n\nimport grpc2 \"example.com/coffee/internal/counter/infras/grpc\"\n",
        ),
        ("internal/counter/infras/grpc/client.go", "package grpc\n"),
        ("pkg/driver/driver.go", "package driver\n"),
        ("pkg/unused/unused.go", "package unused\n"),
    ];
    let services = [("counter", "cmd/counter"), ("web", "cmd/web")];
    let of = |file| owners(&files, &services, file);
    assert_eq!(of("internal/counter/infras/grpc/client.go"), ["counter"]);
    assert_eq!(of("pkg/driver/driver.go"), ["counter"]);
    assert!(of("pkg/unused/unused.go").is_empty());
}

/// Each service is a module; the shared module's path differs from its directory.
#[test]
fn go_sibling_module() {
    let import = "package main\n\nimport \"example.com/kit/broker\"\n";
    let files = [
        (
            "services/order/go.mod",
            "module example.com/order\nreplace example.com/kit => ../../shared\n",
        ),
        ("services/order/main.go", import),
        ("services/mail/go.mod", "module example.com/mail\n"),
        ("services/mail/main.go", import),
        ("services/web/go.mod", "module example.com/web\n"),
        ("services/web/main.go", "package main\n"),
        ("shared/go.mod", "module example.com/kit\n"),
        ("shared/broker/broker.go", "package broker\n"),
    ];
    let services = [
        ("order", "services/order"),
        ("mail", "services/mail"),
        ("web", "services/web"),
    ];
    assert_eq!(
        owners(&files, &services, "shared/broker/broker.go"),
        ["order", "mail"]
    );
}

/// A shared Maven module: the configuration class is imported, the publisher is
/// used by it without an import, the test helper only by a service's test.
#[test]
fn java_shared_module() {
    const LIB: &str = "blocks/src/main/java/blocks/outbox";
    let config = format!("{LIB}/OutboxConfiguration.java");
    let publisher = format!("{LIB}/OutboxPublisher.java");
    let unused = format!("{LIB}/AuditPublisher.java");
    let helper = "blocks/src/main/java/blocks/testbase/Fixture.java";
    let files = [
        (
            "flight/src/main/java/air/flight/App.java",
            "package air.flight;\nimport blocks.outbox.OutboxConfiguration;\n@Import(OutboxConfiguration.class)\npublic class App {}\n",
        ),
        (
            "flight/src/test/java/air/flight/AppTest.java",
            "package air.flight;\nimport blocks.testbase.Fixture;\nclass AppTest extends Fixture {}\n",
        ),
        (
            "web/src/main/java/air/web/App.java",
            "package air.web;\npublic class App {}\n",
        ),
        (
            config.as_str(),
            "package blocks.outbox;\npublic class OutboxConfiguration {\n  Object p() { return new OutboxPublisher(); }\n}\n",
        ),
        (
            publisher.as_str(),
            "package blocks.outbox;\npublic class OutboxPublisher {}\n",
        ),
        (
            unused.as_str(),
            "package blocks.outbox;\npublic class AuditPublisher {}\n",
        ),
        (
            helper,
            "package blocks.testbase;\npublic class Fixture {}\n",
        ),
    ];
    let services = [("flight", "flight"), ("web", "web")];
    let of = |file| owners(&files, &services, file);
    assert_eq!(of(&config), ["flight"]);
    assert_eq!(of(&publisher), ["flight"]);
    assert!(of(&unused).is_empty());
    assert!(of(helper).is_empty());
}

/// Another service's copy of a shared type does not hide the shared one.
#[test]
fn java_copy_in_another_service() {
    let shared = "libs/common/src/main/java/common/EventPublisher.java";
    let copy = "services/mail/src/main/java/common/EventPublisher.java";
    let publisher = "package common;\npublic class EventPublisher {}\n";
    let files = [
        (
            "services/order/src/main/java/order/App.java",
            "package order;\nimport common.EventPublisher;\nclass App { EventPublisher p; }\n",
        ),
        (shared, publisher),
        (copy, publisher),
    ];
    let services = [("order", "services/order"), ("mail", "services/mail")];
    assert_eq!(owners(&files, &services, shared), ["order"]);
    assert_eq!(owners(&files, &services, copy), ["mail"]);
}

/// Shared code at the repository root and in an installable `src` layout package.
/// The facade re-exports both clients; each service owns only the one it uses.
#[test]
fn python_monorepo() {
    let files = [
        (
            "services/order/app/main.py",
            "from shared.clients import StockClient\nfrom kit import broker\n",
        ),
        (
            "services/mail/app/main.py",
            "import kit.broker as b\nfrom shared.clients import UserClient\n",
        ),
        ("services/web/app/main.py", "import broker\n"),
        (
            "shared/clients/__init__.py",
            "from .stock import StockClient\nfrom .user import UserClient\n",
        ),
        ("shared/clients/stock.py", "class StockClient:\n    pass\n"),
        ("shared/clients/user.py", "class UserClient:\n    pass\n"),
        ("libs/kit/pyproject.toml", "[project]\nname = \"kit\"\n"),
        ("libs/kit/src/kit/__init__.py", ""),
        ("libs/kit/src/kit/broker.py", "def publish():\n    pass\n"),
    ];
    let services = [
        ("order", "services/order"),
        ("mail", "services/mail"),
        ("web", "services/web"),
    ];
    let of = |file| owners(&files, &services, file);
    assert_eq!(of("shared/clients/stock.py"), ["order"]);
    assert_eq!(of("shared/clients/user.py"), ["mail"]);
    assert_eq!(of("libs/kit/src/kit/broker.py"), ["order", "mail"]);
}

/// Only the modules of the names that a service uses, also through a package.
#[test]
fn python_star_imports() {
    let files = [
        ("alpha/m.py", "from common import *\n\nload()\n"),
        ("gamma/m.py", "from common import bill\n"),
        ("delta/m.py", "import common\n"),
        (
            "common/__init__.py",
            "from common.api import *\nfrom .bill import *\n",
        ),
        ("common/api.py", "def load():\n    pass\n"),
        ("common/bill.py", "def bill():\n    pass\n"),
    ];
    let services = [("alpha", "alpha"), ("gamma", "gamma"), ("delta", "delta")];
    let of = |file| owners(&files, &services, file);
    assert_eq!(of("common/api.py"), ["alpha", "delta"]);
    assert_eq!(of("common/bill.py"), ["gamma", "delta"]);
}
