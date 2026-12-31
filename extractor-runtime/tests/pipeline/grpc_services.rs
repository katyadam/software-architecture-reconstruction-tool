//! gRPC edges by generated names and proto packages (#129).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use models::MessageRole;

/// `file < service` for a server, `file > service/method` for a client.
fn edges(files: &[(&str, &str)]) -> Vec<String> {
    let root = tempfile::tempdir().expect("tempdir");
    std::fs::write(root.path().join("go.mod"), "module x.y\n").expect("write");
    let records = files.iter().filter_map(|(path, code)| {
        let path = root.path().join(path);
        dispatch_syntactic(code, path.to_str()?).expect("parses")
    });
    let ir = evaluate(
        &build_project_ir(records.collect()),
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    );
    let prefix = format!("{}/", root.path().display());
    let mut found: Vec<String> = ir
        .message_edges
        .iter()
        .map(|edge| {
            let side = if edge.role == MessageRole::Producer {
                '>'
            } else {
                '<'
            };
            let file = edge.file_path.trim_start_matches(&prefix);
            format!("{file} {side} {}", edge.destination)
        })
        .collect();
    found.sort();
    found
}

const GENERATED: (&str, &str) = (
    "gen/orders_grpc.pb.go",
    "package gen\nvar d = grpc.ServiceDesc{\n\tServiceName: \"shop.Orders\",\n}\n",
);

fn go(body: &str) -> String {
    format!("package main\nimport pb \"x.y/gen\"\n{body}\n")
}

#[test]
fn gateway_handler_is_a_client() {
    let gateway = |call: &str| {
        let code = go(&format!("func main() {{\n\t{call}\n}}"));
        edges(&[GENERATED, ("a/main.go", &code)])
    };
    let client = ["a/main.go > shop.Orders"];
    assert_eq!(
        gateway("err := pb.RegisterOrdersHandlerFromEndpoint(ctx, mux, addr, opts)"),
        client
    );
    assert_eq!(gateway("pb.RegisterOrdersHandler(ctx, mux, conn)"), client);
    let by_client = "pb.RegisterOrdersHandlerClient(ctx, mux, pb.NewOrdersClient(conn))";
    assert_eq!(gateway(by_client), client);
    let in_process = gateway("pb.RegisterOrdersHandlerServer(ctx, mux, srv)");
    assert!(
        !in_process.iter().any(|e| e.contains('>')),
        "{in_process:?}"
    );
    // Not generated: no such service is known.
    assert!(gateway("pb.RegisterUsersHandler(ctx, mux, conn)").is_empty());
}

#[test]
fn generated_gateway_file_has_no_edges() {
    let code = "package gen\nfunc RegisterOrdersHandler(ctx C, mux *M, conn *Conn) error {\n\
                \treturn RegisterOrdersHandlerClient(ctx, mux, NewOrdersClient(conn))\n}\n";
    assert!(edges(&[GENERATED, ("gen/orders.pb.gw.go", code)]).is_empty());
}

#[test]
fn stub_is_known_by_its_type() {
    let code = go("type app struct { stockSvcClient pb.OrdersClient }\n\
                   func (a *app) run(ctx C) { a.stockSvcClient.List(ctx, r) }\n\
                   func get(ctx C, other pb.OrdersClient) { other.Get(ctx, r) }");
    let want = [
        "a/main.go > shop.Orders/Get",
        "a/main.go > shop.Orders/List",
    ];
    assert_eq!(edges(&[GENERATED, ("a/main.go", &code)]), want);
}

#[test]
fn call_on_a_stub_runs_no_function_of_the_project() {
    let caller = go("func main() {\n\tc := pb.NewOrdersClient(conn)\n\tc.List(ctx, r)\n}");
    let server = go("type server struct { pay pb.PayClient }\n\
                     func (s *server) List(ctx C, r *R) { s.pay.Pay(ctx, r) }");
    let pay = "package gen\nvar p = grpc.ServiceDesc{\n\tServiceName: \"shop.Pay\",\n}\n";
    let files = [
        GENERATED,
        ("gen/pay_grpc.pb.go", pay),
        ("a/main.go", &caller),
        ("b/main.go", &server),
    ];
    let want = ["a/main.go > shop.Orders/List", "b/main.go > shop.Pay/Pay"];
    assert_eq!(edges(&files), want);
}

/// A call on `value`, a client whose generated code is not in the project.
fn external(value: &str, others: &[(&str, &str)]) -> Vec<String> {
    let code = format!(
        "package main\nimport (\n\tpb \"other.org/gen\"\n\t\"x.y/ports\"\n)\n\
         func main() {{\n\tc := {value}\n\tc.List(ctx)\n}}\n\
         type app struct {{ port ports.OrdersClient }}\n\
         func (a *app) run() {{ a.port.Emit(ctx) }}\n"
    );
    let server = "package main\nfunc main() { pb.RegisterOrdersServer(s, x) }\n";
    let port = "package ports\ntype OrdersClient interface { Emit(c C) }\n";
    let mut files = vec![("a/main.go", code.as_str()), ("s/main.go", server)];
    files.push(("ports/p.go", port));
    files.extend(others);
    edges(&files)
}

#[test]
fn only_generated_clients_are_stubs() {
    let server = "s/main.go < Orders".to_string();
    let call = "a/main.go > Orders/List".to_string();
    let stub = "pb.NewOrdersClient(conn)";
    assert_eq!(external(stub, &[]), [call.clone(), server.clone()]);
    // Another package may use the name.
    let other = (
        "b/c.go",
        "package b\ntype OrdersClient struct { url string }\n",
    );
    assert_eq!(external(stub, &[other]), [call, server]);
}

#[test]
fn argument_of_a_wrapper_with_a_client_is_known() {
    let code = go(
        "type hub struct { client pb.OrdersClient; ch *amqp.Channel }\n\
                   func (h *hub) Emit(key string) { h.ch.Publish(\"ex\", key, false, false, m) }\n\
                   func main() {\n\th := &hub{client: pb.NewOrdersClient(conn), ch: ch}\n\
                   \th.ch.QueueBind(\"q\", \"made\", \"ex\", false, nil)\n\th.Emit(\"made\")\n}",
    );
    let found = edges(&[GENERATED, ("a/main.go", &code)]);
    assert!(
        found.contains(&"a/main.go > ex:made".to_string()),
        "{found:?}"
    );
}

const PROTO: &str = "package shop;\noption java_package = \"com.shop\";\nservice Orders {}\n";
const OTHER_PROTO: &str = "package api;\noption java_package = \"com.api\";\nservice Orders {}\n";

#[test]
fn java_class_leads_to_its_proto() {
    let class = |import: &str, stub: &str| {
        format!(
            "package a;\n{import}\nclass A {{ private {stub}.OrdersBlockingStub s; void go() {{ s.list(r); }} }}"
        )
    };
    let name = |import: &str, stub: &str| {
        let code = class(import, stub);
        let protos = [("p/orders.proto", PROTO), ("q/orders.proto", OTHER_PROTO)];
        edges(&[protos[0], protos[1], ("a/A.java", &code)]).join(" ")
    };
    let shop = "a/A.java > shop.Orders/list";
    assert_eq!(name("import com.shop.OrdersGrpc;", "OrdersGrpc"), shop);
    assert_eq!(name("import com.shop.*;", "OrdersGrpc"), shop);
    let qualified = "com.shop.OrdersGrpc";
    assert_eq!(name("import com.api.OrdersGrpc;", qualified), shop);
    let unknown = "a/A.java > Orders/list";
    assert_eq!(name("import org.other.OrdersGrpc;", "OrdersGrpc"), unknown);
}

#[test]
fn python_module_leads_to_its_proto() {
    let name = |import: &str| {
        let code = format!(
            "{import}\n\ndef go(ch, r):\n    s = orders_pb2_grpc.OrdersStub(ch)\n    s.List(r)\n"
        );
        let files = [
            ("shop/orders.proto", PROTO),
            ("api/orders.proto", OTHER_PROTO),
        ];
        edges(&[files[0], files[1], ("a/app.py", &code)]).join(" ")
    };
    let shop = "a/app.py > shop.Orders/List";
    assert_eq!(name("from shop import orders_pb2_grpc"), shop);
    // Both are as near.
    assert_eq!(name("import orders_pb2_grpc"), "a/app.py > Orders/List");
}

#[test]
fn python_stub_imported_by_name() {
    let code = "from x.admin_pb2_grpc import SuperPayStub\nfrom x.pay_service_pb2_grpc import PayStub\n\n\
                def go(ch, r):\n    PayStub(ch).Charge(r)\n";
    let proto = (
        "protos/pay-service.proto",
        "package shop;\nservice Pay {}\n",
    );
    let want = ["a/app.py > shop.Pay/Charge"];
    assert_eq!(edges(&[proto, ("a/app.py", code)]), want);
}

#[test]
fn java_server_named_twice_is_one() {
    let code = "package a;\nimport com.shop.OrdersGrpc;\n\
                class S extends com.shop.OrdersGrpc.OrdersImplBase { void f() { b.addService(OrdersGrpc.bindService(x)); } }";
    let want = ["a/S.java < shop.Orders"];
    assert_eq!(
        edges(&[("p/orders.proto", PROTO), ("a/S.java", code)]),
        want
    );
}

#[test]
fn plain_client_is_no_stub() {
    let code = go("type app struct { http http.Client }\n\
                   func (a *app) run() { a.http.Get(url) }");
    assert!(edges(&[GENERATED, ("a/main.go", &code)]).is_empty());
}

/// `c := <package>.NewOrdersClient(ch)` and a call of its method, which publishes to RabbitMQ.
#[test]
fn own_client_in_a_package_without_module_is_no_stub() {
    let main = "package main\nimport \"events\"\nfunc main() {\n\tc := events.NewOrdersClient(ch)\n\tc.Publish(\"made\")\n}\n";
    let events = "package events\ntype OrdersClient struct { ch *amqp.Channel }\n\
                  func NewOrdersClient(ch *amqp.Channel) *OrdersClient { return &OrdersClient{ch: ch} }\n\
                  func (o *OrdersClient) Publish(key string) {\n\to.ch.QueueBind(\"q\", key, \"ex\", false, nil)\n\to.ch.Publish(\"ex\", key, false, false, m)\n}\n";
    let found = edges(&[("a/main.go", main), ("lib/events/e.go", events)]);
    let sent = |e: &String| e.contains("> ex:made");
    assert!(found.iter().any(sent), "{found:?}");
}

#[test]
fn unrelated_call_does_not_take_the_edge() {
    let code = go("type app struct { stub pb.OrdersClient }\n\
                   func (a *app) Fetch(ctx C) { a.stub.List(ctx, r) }");
    let other = "package main\nfunc main() { db.Fetch(ctx) }\n";
    let files = [GENERATED, ("a/main.go", &code), ("z/main.go", other)];
    assert_eq!(edges(&files), ["a/main.go > shop.Orders/List"]);
}

#[test]
fn own_handler_function_is_no_gateway() {
    let own = "package gen\nfunc RegisterOrdersHandler(m *Mux, s Svc, l Log) {}\n";
    let code = go("func main() { pb.RegisterOrdersHandler(mux, svc, log) }");
    assert!(edges(&[GENERATED, ("gen/h.go", own), ("a/main.go", &code)]).is_empty());
}

#[test]
fn proto_of_another_module_or_a_test_does_not_count() {
    let name = |import: &str, near: &str| {
        let code =
            format!("{import}\n\ndef go(ch, r):\n    orders_pb2_grpc.OrdersStub(ch).List(r)\n");
        let protos = [
            ("srv/protos/shop/v1/orders.proto", PROTO),
            (near, OTHER_PROTO),
        ];
        edges(&[protos[0], protos[1], ("a/app.py", &code)]).join(" ")
    };
    let shop = "a/app.py > shop.Orders/List";
    let import = "from gen.shop.v1 import orders_pb2_grpc";
    assert_eq!(name(import, "a/protos/orders.proto"), shop);
    assert_eq!(name("import orders_pb2_grpc", "a/tests/orders.proto"), shop);
    let unknown = "a/app.py > Orders/List";
    let import = "from gen import orders_pb2_grpc";
    assert_eq!(name(import, "a/protos/orders.proto"), unknown);
}

/// The edges of a class with `body` and one of `import`, for two services with the name `Orders`.
fn quarkus(import: &str, body: &str) -> String {
    let code = format!("package a;\nimport {import};\n{body}\n");
    let protos = [("p/orders.proto", PROTO), ("q/orders.proto", OTHER_PROTO)];
    edges(&[protos[0], protos[1], ("a/A.java", &code)]).join(" ")
}

const CLIENT: &str = "a/A.java > shop.Orders/list";
const SERVER: &str = "a/A.java < shop.Orders";

#[test]
fn quarkus_reactive_stubs() {
    let calls = |member: &str| format!("class A {{ {member} void go() {{ s.list(r); }} }}");
    let stub = calls("@GrpcClient(\"o\") MutinyOrdersGrpc.MutinyOrdersStub s;");
    assert_eq!(quarkus("com.shop.*", &stub), CLIENT);
    assert_eq!(quarkus("com.shop.MutinyOrdersGrpc", &stub), CLIENT);
    let created = "class A { void go() { MutinyOrdersGrpc.newMutinyStub(c).list(r); } }";
    assert_eq!(quarkus("com.shop.*", created), CLIENT);
    let server = "@GrpcService class A extends MutinyOrdersGrpc.OrdersImplBase {}";
    assert_eq!(quarkus("com.shop.*", server), SERVER);
    let short = "class A extends OrdersImplBase {}";
    let import = "com.shop.MutinyOrdersGrpc.OrdersImplBase";
    assert_eq!(quarkus(import, short), SERVER);
}

#[test]
fn service_with_the_name_of_a_reactive_stub() {
    let proto = "package shop;\noption java_package = \"com.shop\";\nservice MutinyFeed {}\n";
    let code = "import com.shop.MutinyFeedGrpc;\nclass A { MutinyFeedGrpc.MutinyFeedStub s; void go() { s.read(r); } }";
    let found = edges(&[("p/feed.proto", proto), ("a/A.java", code)]);
    assert_eq!(found, ["a/A.java > shop.MutinyFeed/read"]);
}

#[test]
fn quarkus_client_by_the_service_interface() {
    let calls = |member: &str| format!("class A {{ {member} void go() {{ s.list(r); }} }}");
    let injected = calls("@Inject @GrpcClient Orders s;");
    assert_eq!(quarkus("com.shop.*", &injected), CLIENT);
    assert_eq!(quarkus("com.shop.Orders", &injected), CLIENT);
    let by_constructor = calls("final Orders s; A(@GrpcClient(\"o\") Orders s) { this.s = s; }");
    assert_eq!(quarkus("com.shop.Orders", &by_constructor), CLIENT);
    // No service, not annotated, no interface.
    assert_eq!(quarkus("com.other.Orders", &injected), "");
    assert_eq!(quarkus("com.shop.*", &calls("@Inject Orders s;")), "");
    assert_eq!(quarkus("com.shop.*", &calls("@GrpcClient Channel s;")), "");
}

#[test]
fn quarkus_server_by_the_service_interface() {
    let server = "@GrpcService class A implements Closeable, /* the */ Orders {}";
    assert_eq!(quarkus("com.shop.*", server), SERVER);
    assert_eq!(quarkus("com.model.Orders", server), "");
    let own = format!("{server}\ninterface Orders {{}}");
    assert_eq!(quarkus("com.shop.*", &own), "");
    let bean = "@Service class A implements Orders {}";
    assert_eq!(quarkus("com.shop.*", bean), "");
}

#[test]
fn two_definitions_with_one_java_name_leave_the_simple_name() {
    let v2 = PROTO.replace("package shop;", "package shop.v2;");
    let code = "import com.shop.*;\n@GrpcService class A implements Orders {}";
    let files = [
        ("p/orders.proto", PROTO),
        ("q/orders.proto", v2.as_str()),
        ("a/A.java", code),
    ];
    assert_eq!(edges(&files), ["a/A.java < Orders"]);
}
