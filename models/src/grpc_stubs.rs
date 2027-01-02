//! Language-neutral gRPC stub resolution. A call `<recv>.<Method>(...)` whose
//! receiver is bound to a generated client stub becomes a producer to
//! `<Service>/<Method>`; a server registration becomes a consumer of
//! `<Service>`. Each extractor supplies [`GrpcStubRules`] for its generated
//! names (Java `UserServiceGrpc.newBlockingStub`, Python `UserServiceStub`,
//! ...); binding lookup, receiver chains and edges are shared here.

use std::collections::{BTreeSet, HashMap};

use crate::assignments::{Assignment, AssignmentKey, Scope};
use crate::ir::{language::Language, project::Sited};
use crate::{
    Argument, CallStatement, CommunicationProtocol, MessageDestinationKind, MessageEdge,
    MessageRole, ParsedCallStatement,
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
    calls: &[ParsedCallStatement],
    assignments: &HashMap<AssignmentKey, Assignment>,
    file_path: &str,
) -> Vec<Sited<MessageEdge>> {
    let bindings = Bindings::new(rules, assignments, calls);
    let found = calls
        .iter()
        .filter(|c| !c.metadata.is_decorator)
        .flat_map(|call| {
            let edges = call_edges(rules, &bindings, &call.metadata, file_path);
            edges.into_iter().map(|edge| Sited::at(call, edge))
        })
        .collect();
    finish(found)
}

/// Drops servers in test files (fakes, not deployed services) and keeps one
/// consumer per (file, service), so a server found twice links once.
pub fn finish(edges: Vec<Sited<MessageEdge>>) -> Vec<Sited<MessageEdge>> {
    let mut seen = BTreeSet::new();
    edges
        .into_iter()
        .filter(|e| {
            e.role != MessageRole::Consumer
                || (!Language::from_path(&e.file_path).is_test_path(&e.file_path)
                    && seen.insert((e.file_path.clone(), e.destination.clone())))
        })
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

/// One stub binding: where it was assigned, its class if known, its service.
struct Binding {
    scope: Scope,
    class: Option<String>,
    service: String,
}

/// Receiver names bound to a stub service, per kind and name.
struct Bindings {
    by_name: HashMap<(Kind, String), Vec<Binding>>,
    implicit_member: bool,
}

impl Bindings {
    fn new(
        rules: &dyn GrpcStubRules,
        assignments: &HashMap<AssignmentKey, Assignment>,
        calls: &[ParsedCallStatement],
    ) -> Self {
        let classes = function_classes(calls);
        let mut by_name: HashMap<(Kind, String), Vec<Binding>> = HashMap::new();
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
            let class = match &key.scope {
                Scope::Class(class) => Some(class.clone()),
                Scope::Function(f) => classes.get(f).cloned().flatten(),
                Scope::Global => None,
            };
            let entry = by_name.entry((kind, name.to_string())).or_default();
            entry.push(Binding {
                scope: key.scope.clone(),
                class,
                service,
            });
        }
        let implicit_member = rules.implicit_member();
        Self {
            by_name,
            implicit_member,
        }
    }

    /// A member: its bindings in the call's class (or of unknown class). A
    /// local: the call's own function, then module scope, then (where fields
    /// are implicit) a member of that name.
    fn lookup(&self, receiver: &str, call: &CallStatement) -> Vec<String> {
        let class = call.enclosing_class_name.as_ref();
        let same_class =
            |b: &Binding| b.class.is_none() || class.is_none() || b.class.as_ref() == class;
        if let Some(name) = member(receiver) {
            return self.services(Kind::Member, name, same_class);
        }
        let own = call.enclosing_function_name.clone().map(Scope::Function);
        let local = self.services(Kind::Local, receiver, |b| Some(&b.scope) == own.as_ref());
        if !local.is_empty() {
            return local;
        }
        let global = self.services(Kind::Local, receiver, |b| b.scope == Scope::Global);
        if !global.is_empty() || !self.implicit_member {
            return global;
        }
        self.services(Kind::Member, receiver, same_class)
    }

    fn services(&self, kind: Kind, name: &str, keep: impl Fn(&Binding) -> bool) -> Vec<String> {
        let Some(found) = self.by_name.get(&(kind, name.to_string())) else {
            return vec![];
        };
        let unique: BTreeSet<&String> = found
            .iter()
            .filter(|b| keep(b))
            .map(|b| &b.service)
            .collect();
        unique.into_iter().cloned().collect()
    }
}

/// The class of each function in `calls`; `None` when two classes share a name.
fn function_classes(calls: &[ParsedCallStatement]) -> HashMap<String, Option<String>> {
    let mut classes: HashMap<String, Option<String>> = HashMap::new();
    for c in calls.iter().map(|call| &call.metadata) {
        let (Some(f), Some(class)) = (&c.enclosing_function_name, &c.enclosing_class_name) else {
            continue;
        };
        classes
            .entry(f.clone())
            .and_modify(|known| {
                if known.as_ref() != Some(class) {
                    *known = None;
                }
            })
            .or_insert_with(|| Some(class.clone()));
    }
    classes
}

/// `stub` of `this.stub` / `self.stub`; `None` for any other receiver.
fn member(receiver: &str) -> Option<&str> {
    ["this", "self"]
        .iter()
        .find_map(|p| receiver.strip_prefix(p)?.trim_start().strip_prefix('.'))
        .map(str::trim_start)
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

/// Splits at the last `.` outside brackets: `a.b(x.y).c` -> (`a.b(x.y)`, `c`). The parts of a
/// chain can stand on lines of their own.
pub fn split_member(expr: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    for (i, ch) in expr.char_indices().rev() {
        match ch {
            ')' | ']' => depth += 1,
            '(' | '[' => depth = depth.saturating_sub(1),
            '.' if depth == 0 => return Some((expr[..i].trim_end(), expr[i + 1..].trim_start())),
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
        unresolved: vec![],
    }
}

pub mod service_names;
#[cfg(test)]
mod tests;
