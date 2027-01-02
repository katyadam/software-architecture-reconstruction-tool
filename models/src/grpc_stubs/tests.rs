use super::*;
use crate::source_code::SourceSpan;

/// Toy naming: `make<S>(ch)` builds a stub, `<S>Stub` is its type,
/// `serve<S>` registers a server, `opt` is an option, `later` a wrapper.
struct Toy;

impl GrpcStubRules for Toy {
    fn constructor_service(&self, expr: &str) -> Option<String> {
        let callee = strip_call(expr);
        (callee != expr.trim())
            .then(|| {
                callee
                    .rsplit('.')
                    .next()?
                    .strip_prefix("make")
                    .map(str::to_string)
            })
            .flatten()
    }
    fn type_service(&self, ty: &str) -> Option<String> {
        ty.strip_suffix("Stub").map(str::to_string)
    }
    fn server_call_service(&self, callee: &str) -> Option<String> {
        callee
            .rsplit('.')
            .next()?
            .strip_prefix("serve")
            .map(str::to_string)
    }
    fn is_stub_option(&self, method: &str) -> bool {
        method == "opt"
    }
    fn is_rpc_wrapper(&self, method: &str) -> bool {
        method == "later"
    }
    fn implicit_member(&self) -> bool {
        true
    }
}

fn call(name: &str, function: &str) -> CallStatement {
    CallStatement {
        function_name: name.into(),
        arguments: vec![],
        enclosing_function_name: Some(function.into()),
        enclosing_class_name: None,
        enclosing_function_hash: None,
        is_self_invoke: false,
        is_super_invoke: false,
        invoked_on: None,
        source_span: Default::default(),
        is_decorator: false,
    }
}

fn assign(scope: Scope, name: &str, ty: &str, value: &str) -> (AssignmentKey, Assignment) {
    let key = AssignmentKey {
        scope,
        variable_name: name.into(),
    };
    let a = Assignment {
        variable_name: name.into(),
        variable_type: ty.into(),
        value: value.into(),
        literal: false,
    };
    (key, a)
}

/// `call`, 7 bytes after the start of its function.
fn parsed(call: &CallStatement) -> ParsedCallStatement {
    ParsedCallStatement {
        metadata: call.clone(),
        call_span: SourceSpan::new(17, 20),
        function_span: Some(SourceSpan::new(10, 30)),
        raw_arguments: vec![],
        literal_arguments: vec![],
        assigned_to: None,
    }
}

fn destinations(calls: &[CallStatement], assigns: Vec<(AssignmentKey, Assignment)>) -> Vec<String> {
    let map: HashMap<_, _> = assigns.into_iter().collect();
    let calls: Vec<_> = calls.iter().map(parsed).collect();
    edges(&Toy, &calls, &map, "f.x")
        .into_iter()
        .inspect(|e| assert_eq!(e.offset, Some(7)))
        .map(|e| format!("{:?} {}", e.role, e.destination))
        .collect()
}

#[test]
fn local_binding_and_member_field() {
    let assigns = vec![
        assign(Scope::Function("f".into()), "s", "", "pb.makeUsers(ch)"),
        assign(
            Scope::Function("init".into()),
            "self.p",
            "",
            "pb.makeProducts(ch)",
        ),
        assign(Scope::Class("C".into()), "t", "OrdersStub", ""),
    ];
    let calls = [
        call("s.Register", "f"),
        call("self.p.Get(req)", "g"),
        call("this.t.place(req)", "g"),
        call("other.Get", "f"),
    ];
    assert_eq!(
        destinations(&calls, assigns),
        vec![
            "Producer Users/Register",
            "Producer Products/Get",
            "Producer Orders/place"
        ]
    );
}

#[test]
fn inline_constructor_options_and_wrappers() {
    let calls = [
        call("pb.makeUsers(ch).Login(req)", "f"),
        call("s.opt(5, x).Verify(req)", "f"),
        call("s.Get.later(req)", "f"),
        call("pb.makeUsers(ch)", "f"),
        call("s.opt(5, x)", "f"),
    ];
    let assigns = vec![assign(Scope::Global, "s", "", "pb.makeUsers(ch)")];
    assert_eq!(
        destinations(&calls, assigns),
        vec![
            "Producer Users/Login",
            "Producer Users/Verify",
            "Producer Users/Get"
        ]
    );
}

#[test]
fn locals_are_scoped_and_apart_from_members() {
    let assigns = vec![
        assign(Scope::Function("f".into()), "s", "", "makeA(ch)"),
        assign(Scope::Function("g".into()), "s", "", "makeB(ch)"),
        assign(Scope::Function("init".into()), "self.s", "", "makeC(ch)"),
        assign(Scope::Global, "G", "", "makeD(ch)"),
    ];
    let calls = [
        call("s.M", "f"),
        call("s.M", "h"),
        call("self.s.M", "f"),
        call("G.M", "f"),
    ];
    assert_eq!(
        destinations(&calls, assigns),
        vec![
            "Producer A/M",
            "Producer C/M",
            "Producer C/M",
            "Producer D/M"
        ]
    );
}

#[test]
fn server_registration_is_consumer() {
    let calls = [call("pb.serveUsers(impl, server)", "main")];
    assert_eq!(destinations(&calls, vec![]), vec!["Consumer Users"]);
}

#[test]
fn split_and_strip_respect_brackets() {
    assert_eq!(strip_call("a.b(x).c(y, z(1))"), "a.b(x).c");
    assert_eq!(split_member("a.b(x.y).c"), Some(("a.b(x.y)", "c")));
    assert_eq!(split_member("a\n  .b(x)\n  .c"), Some(("a\n  .b(x)", "c")));
    assert_eq!(member("this\n  .stub"), Some("stub"));
    assert_eq!(member("thisStub.a"), None);
    assert_eq!(split_member("plain"), None);
}

#[test]
fn member_binding_keeps_to_its_class() {
    let assigns = vec![
        assign(Scope::Class("A".into()), "stub", "UsersStub", ""),
        assign(Scope::Class("B".into()), "stub", "OrdersStub", ""),
    ];
    let mut c = call("this.stub.Get", "go");
    c.enclosing_class_name = Some("A".into());
    assert_eq!(destinations(&[c], assigns), vec!["Producer Users/Get"]);
}

#[test]
fn finish_drops_test_servers_and_duplicates() {
    let server = |path: &str| {
        let edge = call_edge(MessageRole::Consumer, "S".into(), &call("x", "f"), path);
        edge.into()
    };
    let kept = finish(vec![
        server("a/Main.java"),
        server("a/Main.java"),
        server("a/src/test/java/Fake.java"),
    ]);
    assert_eq!(kept.len(), 1);
}
