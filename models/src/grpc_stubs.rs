//! Language-neutral gRPC stub resolution. A call `<recv>.<Method>(...)` whose
//! receiver is bound to a generated client stub becomes a producer to
//! `<Service>/<Method>`; a server registration becomes a consumer of
//! `<Service>`. Each extractor supplies [`GrpcStubRules`] for its generated
//! names (Java `UserServiceGrpc.newBlockingStub`, Python `UserServiceStub`,
//! ...); binding lookup, receiver chains and edges are shared here.

use std::collections::{BTreeSet, HashMap};

use crate::assignments::{Assignment, AssignmentKey, Scope};
use crate::{
    Argument, CallStatement, CommunicationProtocol, MessageDestinationKind, MessageEdge,
    MessageRole,
};

/// Generated-code naming of one language. Every method gets one expression
/// or name and answers the proto service it names, if any.
pub trait GrpcStubRules {
    /// Service built by a stub constructor call, e.g. `XGrpc.newStub(ch)`.
    fn constructor_service(&self, expr: &str) -> Option<String>;
    /// Service of a declared stub type; untyped languages keep the default.
    fn type_service(&self, _ty: &str) -> Option<String> {
        None
    }
    /// Service a callee registers as a server, e.g. `add_XServicer_to_server`.
    fn server_call_service(&self, _callee: &str) -> Option<String> {
        None
    }
    /// A stub method returning a stub (`withDeadlineAfter`), skipped in a chain.
    fn is_stub_option(&self, _method: &str) -> bool {
        false
    }
    /// A method invoking its receiver's RPC (`stub.Get.future(req)`).
    fn is_rpc_wrapper(&self, _method: &str) -> bool {
        false
    }
    /// A bare name may name a field of the enclosing object (Java, not Python).
    fn implicit_member(&self) -> bool {
        false
    }
}

/// Producers for stub calls and consumers for server registrations in `calls`.
pub fn edges(
    rules: &dyn GrpcStubRules,
    calls: &[CallStatement],
    assignments: &HashMap<AssignmentKey, Assignment>,
    file_path: &str,
) -> Vec<MessageEdge> {
    let bindings = Bindings::new(rules, assignments);
    calls
        .iter()
        .filter(|c| !c.is_decorator)
        .flat_map(|call| call_edges(rules, &bindings, call, file_path))
        .collect()
}

fn call_edges(
    rules: &dyn GrpcStubRules,
    bindings: &Bindings,
    call: &CallStatement,
    file_path: &str,
) -> Vec<MessageEdge> {
    let callee = strip_call(&call.function_name);
    if let Some(service) = rules.server_call_service(callee) {
        return vec![call_edge(MessageRole::Consumer, service, call, file_path)];
    }
    let Some((receiver, method)) = rpc_target(rules, callee) else {
        return vec![];
    };
    let services = match rules.constructor_service(receiver) {
        Some(service) => vec![service],
        None => bindings.lookup(receiver, call),
    };
    services
        .into_iter()
        .map(|s| {
            call_edge(
                MessageRole::Producer,
                format!("{s}/{method}"),
                call,
                file_path,
            )
        })
        .collect()
}

/// `(receiver, method)` of a callee, skipping stub options and RPC wrappers.
fn rpc_target<'a>(rules: &dyn GrpcStubRules, callee: &'a str) -> Option<(&'a str, &'a str)> {
    let (mut receiver, mut method) = split_member(callee)?;
    if rules.is_rpc_wrapper(method) {
        (receiver, method) = split_member(receiver)?;
    }
    if rules.is_stub_option(method) {
        return None;
    }
    while let Some((inner, option)) = split_member(strip_call(receiver)) {
        if receiver == strip_call(receiver) || !rules.is_stub_option(option) {
            break;
        }
        receiver = inner;
    }
    (!method.is_empty()).then_some((receiver, method))
}

/// Whether a name is a local (function or module) or a member of `this`/`self`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Local,
    Member,
}

/// Receiver names bound to a stub service, per kind, name and scope.
struct Bindings {
    by_name: HashMap<(Kind, String), Vec<(Scope, String)>>,
    implicit_member: bool,
}

impl Bindings {
    fn new(rules: &dyn GrpcStubRules, assignments: &HashMap<AssignmentKey, Assignment>) -> Self {
        let mut by_name: HashMap<(Kind, String), Vec<(Scope, String)>> = HashMap::new();
        for (key, a) in assignments {
            let service = rules
                .constructor_service(&a.value)
                .or_else(|| rules.type_service(&a.variable_type));
            let Some(service) = service else { continue };
            let (kind, name) = match (member(&key.variable_name), &key.scope) {
                (Some(name), _) => (Kind::Member, name),
                (None, Scope::Class(_)) => (Kind::Member, key.variable_name.as_str()),
                (None, _) => (Kind::Local, key.variable_name.as_str()),
            };
            let entry = by_name.entry((kind, name.to_string())).or_default();
            entry.push((key.scope.clone(), service));
        }
        let implicit_member = rules.implicit_member();
        Self {
            by_name,
            implicit_member,
        }
    }

    /// A member: any of its bindings. A local: the call's own function, then
    /// module scope, then (where fields are implicit) a member of that name.
    fn lookup(&self, receiver: &str, call: &CallStatement) -> Vec<String> {
        if let Some(name) = member(receiver) {
            return self.services(Kind::Member, name, |_| true);
        }
        let own = call.enclosing_function_name.clone().map(Scope::Function);
        let local = self.services(Kind::Local, receiver, |s| Some(s) == own.as_ref());
        if !local.is_empty() {
            return local;
        }
        let global = self.services(Kind::Local, receiver, |s| *s == Scope::Global);
        if !global.is_empty() || !self.implicit_member {
            return global;
        }
        self.services(Kind::Member, receiver, |_| true)
    }

    fn services(&self, kind: Kind, name: &str, keep: impl Fn(&Scope) -> bool) -> Vec<String> {
        let Some(found) = self.by_name.get(&(kind, name.to_string())) else {
            return vec![];
        };
        let unique: BTreeSet<&String> = found
            .iter()
            .filter(|(s, _)| keep(s))
            .map(|(_, v)| v)
            .collect();
        unique.into_iter().cloned().collect()
    }
}

/// `stub` of `this.stub` / `self.stub`; `None` for any other receiver.
fn member(receiver: &str) -> Option<&str> {
    ["this.", "self."]
        .iter()
        .find_map(|p| receiver.strip_prefix(p))
        .filter(|name| !name.contains('.'))
}

/// Callee without a trailing argument list: `a.b(x).c(y)` -> `a.b(x).c`.
pub fn strip_call(expr: &str) -> &str {
    let expr = expr.trim();
    if !expr.ends_with(')') {
        return expr;
    }
    let mut depth = 0usize;
    for (i, ch) in expr.char_indices().rev() {
        match ch {
            ')' => depth += 1,
            '(' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return expr[..i].trim_end();
                }
            }
            _ => {}
        }
    }
    expr
}

/// Splits at the last `.` outside brackets: `a.b(x.y).c` -> (`a.b(x.y)`, `c`).
pub fn split_member(expr: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    for (i, ch) in expr.char_indices().rev() {
        match ch {
            ')' | ']' => depth += 1,
            '(' | '[' => depth = depth.saturating_sub(1),
            '.' if depth == 0 => return Some((&expr[..i], &expr[i + 1..])),
            _ => {}
        }
    }
    None
}

fn call_edge(
    role: MessageRole,
    destination: String,
    call: &CallStatement,
    file_path: &str,
) -> MessageEdge {
    let function = call.enclosing_function_name.clone().unwrap_or_default();
    let hash = call.enclosing_function_hash.clone().unwrap_or_default();
    edge(
        role,
        destination,
        function,
        hash,
        call.arguments.clone(),
        file_path,
    )
}

/// One gRPC edge; `destination` is `<Service>` or `<Service>/<Method>`.
pub fn edge(
    role: MessageRole,
    destination: String,
    function_name: String,
    function_hash: String,
    call_arguments: Vec<Argument>,
    file_path: &str,
) -> MessageEdge {
    MessageEdge {
        protocol: CommunicationProtocol::Grpc,
        role,
        destination_kind: MessageDestinationKind::GrpcService,
        destination,
        exchange: None,
        routing_key: None,
        queue: None,
        topic: None,
        handler: None,
        function_name,
        function_hash,
        call_arguments,
        file_path: file_path.to_string(),
    }
}

#[cfg(test)]
mod tests;
