use java_extractor::extraction::extract_syntactic;
use models::CommunicationProtocol;

/// `Role destination` of every gRPC edge in `code`, sorted.
fn grpc_edges(code: &str) -> Vec<String> {
    let record = extract_syntactic(code, "gw/src/main/java/Gateway.java")
        .expect("Java extraction should succeed");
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
