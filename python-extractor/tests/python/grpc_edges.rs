use models::ir::project::TypedFileRecord;
use models::{CommunicationProtocol, MessageRole};
use python_extractor::extraction::message_edges::grpc::resolve;
use python_extractor::extraction::parse::{extract_syntactic, identify};

/// `Role destination` of every gRPC edge in `code`.
fn grpc_edges(code: &str) -> Vec<String> {
    grpc_edges_at(code, "svc/app.py")
}

fn grpc_edges_at(code: &str, path: &str) -> Vec<String> {
    let record = extract_syntactic(code, path).expect("Python extraction should succeed");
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

#[test]
fn self_stub_belongs_to_its_class() {
    let code = r#"
import users_pb2_grpc
import orders_pb2_grpc

class Users:
    def connect_users(self, ch):
        self.stub = users_pb2_grpc.UsersStub(ch)

    def get(self, req):
        return self.stub.Get(req)

class Orders:
    def connect_orders(self, ch):
        self.stub = orders_pb2_grpc.OrdersStub(ch)

    def place(self, req):
        return self.stub.Place(req)
"#;
    assert_eq!(
        grpc_edges(code),
        vec!["Producer Orders/Place", "Producer Users/Get"]
    );
}

#[test]
fn test_fake_servicer_is_no_consumer() {
    let code = r#"
import users_pb2_grpc

def fake_server(server):
    users_pb2_grpc.add_UsersServicer_to_server(FakeUsers(), server)
"#;
    assert!(grpc_edges_at(code, "svc/tests/test_users.py").is_empty());
}

#[test]
fn grpc_calls_keep_their_place() {
    let code = r#"
import orders_pb2_grpc
def place(ch, req):
    stub = orders_pb2_grpc.OrdersStub(ch)
    check(req)
    return stub.Place(req)
"#;
    let record = extract_syntactic(code, "svc/o.py").expect("Python extraction should succeed");
    let mut files = [TypedFileRecord::from(record)];
    identify(&mut files[0]);
    let is_at_call = |file: &TypedFileRecord| {
        let edge = &file.raw_message_edges[0];
        let offset = edge.offset.expect("place of the call") as usize;
        let function = &code[code.find("def place").expect("function in source")..];
        assert_eq!(&function[offset..], "stub.Place(req)\n");
    };
    is_at_call(&files[0]);
    // Also when the edges get the proto names of their services.
    resolve(&mut files);
    is_at_call(&files[0]);
}
