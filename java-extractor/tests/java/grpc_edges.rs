use java_extractor::extraction::extract_syntactic;
use models::CommunicationProtocol;

/// `Role destination` of every gRPC edge in `code`, sorted.
fn grpc_edges(code: &str) -> Vec<String> {
    grpc_edges_at(code, "gw/src/main/java/Gateway.java")
}

fn grpc_edges_at(code: &str, path: &str) -> Vec<String> {
    let record = extract_syntactic(code, path).expect("Java extraction should succeed");
    let mut edges: Vec<_> = record
        .raw_message_edges
        .iter()
        .filter(|e| e.protocol == CommunicationProtocol::Grpc)
        .map(|e| format!("{:?} {}", e.role, e.destination))
        .collect();
    edges.sort();
    edges
}

#[test]
fn identifies_java_grpc_stub_calls() {
    let code = r#"
package com.acme.gw;
import io.grpc.ManagedChannel;
import com.acme.proto.UserServiceGrpc;
import com.acme.proto.ProductServiceGrpc.ProductServiceBlockingStub;

public class Gateway {
    @GrpcClient("product")
    private ProductServiceBlockingStub productStub;
    private final UserServiceGrpc.UserServiceBlockingStub userStub;
    private OrderServiceGrpc.OrderServiceFutureStub orders = OrderServiceGrpc.newFutureStub(ch);

    public Gateway(ManagedChannel channel) {
        this.userStub = UserServiceGrpc.newBlockingStub(channel);
    }

    public void register(Req req) {
        userStub.register(req);
        this.userStub.withDeadlineAfter(5, TimeUnit.SECONDS).login(req);
        productStub.getProduct(req);
        UserServiceGrpc.UserServiceBlockingStub local = UserServiceGrpc.newBlockingStub(channel);
        local.verify(req);
        UserServiceGrpc.newStub(channel).logout(req, observer);
        orders.place(req);
    }
}
"#;
    assert_eq!(
        grpc_edges(code),
        vec![
            "Producer OrderService/place",
            "Producer ProductService/getProduct",
            "Producer UserService/login",
            "Producer UserService/logout",
            "Producer UserService/register",
            "Producer UserService/verify",
        ]
    );
}

#[test]
fn identifies_java_grpc_servers() {
    let code = r#"
package com.acme.auth;
import com.acme.proto.UserServiceGrpc;
import com.acme.proto.AuditServiceGrpc.AuditServiceImplBase;

@GrpcService
public class UserServiceImpl extends UserServiceGrpc.UserServiceImplBase {
    @Override public void register(Req r, StreamObserver<Resp> o) {}
}

class Audit extends AuditServiceImplBase {}

class Orders implements OrderServiceGrpc.AsyncService {}

class Main {
    void start() {
        ServerBuilder.forPort(1).addService(PriceServiceGrpc.bindService(new Prices())).build();
    }
}
"#;
    assert_eq!(
        grpc_edges(code),
        vec![
            "Consumer AuditService",
            "Consumer OrderService",
            "Consumer PriceService",
            "Consumer UserService",
        ]
    );
}

#[test]
fn stub_types_without_grpc_class_are_no_grpc() {
    let code = r#"
class Payments {
    private PaymentStub stub;
    void pay() { stub.charge(1); }
}
"#;
    assert!(grpc_edges(code).is_empty());
}

#[test]
fn rpc_named_with_is_an_rpc_not_an_option() {
    let code = r#"
import com.acme.proto.BankGrpc;
class Teller {
    private BankGrpc.BankBlockingStub bank;
    void pay() { bank.withDeadlineAfter(1, SECONDS).withdraw(req); bank.withdraw(req); }
}
"#;
    assert_eq!(
        grpc_edges(code),
        vec!["Producer Bank/withdraw", "Producer Bank/withdraw"]
    );
}

#[test]
fn member_stub_belongs_to_its_class() {
    let code = r#"
import com.acme.proto.UserServiceGrpc;
import com.acme.proto.ProductServiceGrpc;
class Users {
    private UserServiceGrpc.UserServiceBlockingStub stub;
    void go() { stub.get(req); }
}
class Products {
    private ProductServiceGrpc.ProductServiceBlockingStub stub;
    void go2() { stub.list(req); }
}
"#;
    assert_eq!(
        grpc_edges(code),
        vec!["Producer ProductService/list", "Producer UserService/get"]
    );
}

#[test]
fn server_found_twice_links_once() {
    let code = r#"
import com.acme.proto.PriceServiceGrpc;
class Prices extends PriceServiceGrpc.PriceServiceImplBase {
    void start() { server.addService(PriceServiceGrpc.bindService(this)); }
}
"#;
    assert_eq!(grpc_edges(code), vec!["Consumer PriceService"]);
}

#[test]
fn test_fake_server_is_no_consumer() {
    let code = r#"
import com.acme.proto.UserServiceGrpc;
class FakeUsers extends UserServiceGrpc.UserServiceImplBase {}
"#;
    assert!(grpc_edges_at(code, "gw/src/test/java/FakeUsers.java").is_empty());
}

#[test]
fn chain_over_several_lines() {
    let code = r#"
import com.acme.proto.BankGrpc;
class Teller {
    private BankGrpc.BankBlockingStub bank;
    void pay() {
        bank
                .withDeadlineAfter(1, SECONDS)
                .withdraw(req);
        this
                .bank
                .withDeadlineAfter(1, SECONDS)
                .deposit(req);
        BankGrpc
                .newBlockingStub(channel)
                .withDeadlineAfter(1, SECONDS)
                .close(req);
    }
}
"#;
    let want = ["close", "deposit", "withdraw"].map(|m| format!("Producer Bank/{m}"));
    assert_eq!(grpc_edges(code), want);
}

#[test]
fn comments_in_a_chain() {
    let code = r#"
import com.acme.proto.BankGrpc;
class Teller {
    private BankGrpc.BankBlockingStub bank;
    void pay() {
        bank // it's (a.b
                .withDeadlineAfter(1, SECONDS) /* c.d( */
                .withdraw(req);
    }
}
"#;
    assert_eq!(grpc_edges(code), ["Producer Bank/withdraw"]);
}

#[test]
fn method_of_a_stub_as_an_argument() {
    let code = r#"
import com.acme.proto.BankGrpc;
class Teller {
    private BankGrpc.BankBlockingStub bank;
    private Repo repo;
    void pay() {
        requests.forEach(bank::withdraw);
        requests.map(this.bank::deposit).filter(repo::find).map(BankGrpc::newBlockingStub);
    }
}
"#;
    assert_eq!(
        grpc_edges(code),
        ["Producer Bank/deposit", "Producer Bank/withdraw"]
    );
}

#[test]
fn grpc_calls_keep_their_place() {
    let code = r#"
import com.acme.proto.UserServiceGrpc;
class Gateway {
    private UserServiceGrpc.UserServiceBlockingStub users;
    void login(Req req) {
        check(req);
        users.withDeadlineAfter(5, SECONDS).login(req);
        retry(users::verify);
    }
}
class Users extends UserServiceGrpc.UserServiceImplBase {}
"#;
    let record = extract_syntactic(code, "gw/src/main/java/Gateway.java").unwrap();
    let start = code.find("void login").unwrap();
    let edges = record.raw_message_edges.iter();
    let mut places: Vec<_> = edges
        .map(|e| {
            let line = |offset| code[start + offset as usize..].lines().next();
            (e.destination.as_str(), e.offset.and_then(line))
        })
        .collect();
    places.sort();
    let login = "users.withDeadlineAfter(5, SECONDS).login(req);";
    assert_eq!(
        places,
        [
            // A server is no call.
            ("UserService", None),
            ("UserService/login", Some(login)),
            ("UserService/verify", Some("retry(users::verify);")),
        ]
    );
}
