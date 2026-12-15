use models::ir::project::TypedFileRecord;
use models::{CommunicationProtocol, MessageRole};
use python_extractor::extraction::parse::{extract_syntactic, identify};

/// `Role destination` of every gRPC edge in `code`.
fn grpc_edges(code: &str) -> Vec<String> {
    let record = extract_syntactic(code, "svc/app.py").expect("Python extraction should succeed");
    let mut typed = TypedFileRecord::from(record);
    identify(&mut typed);
    let mut edges: Vec<_> = typed
        .raw_message_edges
        .iter()
        .filter(|e| e.protocol == CommunicationProtocol::Grpc)
        .map(|e| format!("{:?} {}", e.role, e.destination))
        .collect();
    edges.sort();
    edges
}

#[test]
fn identifies_python_grpc_stubs_and_servicer_registration() {
    let code = r#"
import grpc
import user_pb2_grpc
from proto import product_pb2_grpc as ppg

channel = grpc.insecure_channel("auth:50051")

class Gateway:
    def __init__(self, channel):
        self.stub = ppg.ProductServiceStub(channel)

    def get(self, req):
        return self.stub.GetProduct(req)

def register(req):
    stub = user_pb2_grpc.UserServiceStub(grpc.insecure_channel("x"))
    stub.Verify.future(req)
    return stub.Register(req, timeout=3)

def inline(req):
    return user_pb2_grpc.UserServiceStub(channel).Login(req)

def serve():
    server = grpc.server(None)
    user_pb2_grpc.add_UserServiceServicer_to_server(UserServicer(), server)
"#;
    assert_eq!(
        grpc_edges(code),
        vec![
            "Consumer UserService",
            "Producer ProductService/GetProduct",
            "Producer UserService/Login",
            "Producer UserService/Register",
            "Producer UserService/Verify",
        ]
    );
}

#[test]
fn stub_named_class_without_generated_import_is_no_grpc() {
    let code = r#"
from unittest import mock

def make():
    stub = mock.ServiceStub(None)
    return stub.Call(1)
"#;
    assert!(grpc_edges(code).is_empty());
}

#[test]
fn producer_role_is_initiator_side() {
    let code = r#"
import orders_pb2_grpc
def place(ch, req):
    orders_pb2_grpc.OrdersStub(ch).Place(req)
"#;
    let record = extract_syntactic(code, "svc/o.py").expect("Python extraction should succeed");
    let mut typed = TypedFileRecord::from(record);
    identify(&mut typed);
    let edge = &typed.raw_message_edges[0];
    assert_eq!(edge.role, MessageRole::Producer);
    assert!(
        edge.function_name.starts_with("place("),
        "{}",
        edge.function_name
    );
}
