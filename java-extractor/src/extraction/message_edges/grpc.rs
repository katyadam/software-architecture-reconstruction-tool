//! Java adapter for `models::grpc_stubs`: grpc-java generated stubs
//! (`<S>Grpc.newBlockingStub(channel)`, `<S>Grpc.<S>BlockingStub` fields) and
//! servers (`extends <S>Grpc.<S>ImplBase`, `<S>Grpc.AsyncService`, `bindService`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

use models::grpc_stubs::service_names::simple_name;
use models::grpc_stubs::{self, GrpcStubRules, split_member, strip_call};
use models::ir::project::Sited;
use models::{
    Assignment, AssignmentKey, CallStatement, MessageEdge, MessageRole, ParsedCallStatement,
};
use regex::Regex;
use tree_sitter::Tree;

use super::grpc_interfaces::{self, INTERFACE};

const GRPC_CLASS_SUFFIX: &str = "Grpc";
const STUB_SUFFIXES: &[&str] = &["BlockingV2Stub", "BlockingStub", "FutureStub", "Stub"];
/// Starts the name of the class with the reactive stubs that Quarkus generates for a service:
/// `MutinyOrdersGrpc.MutinyOrdersStub`, `MutinyOrdersGrpc.OrdersImplBase`.
pub(super) const MUTINY: &str = "Mutiny";
const MUTINY_STUB: &str = "MutinyStub";
/// In the `@Generated` of the stubs, clients and server adapters that Quarkus writes: they stand
/// in each service that has the `.proto` file.
const GENERATED: &str = "Mutiny Grpc generator";
const CONSTRUCTOR_PREFIX: &str = "new";
/// grpc-java `AbstractStub` methods returning a configured stub.
const STUB_OPTIONS: &[&str] = &[
    "withCallCredentials",
    "withChannel",
    "withCompression",
    "withDeadline",
    "withDeadlineAfter",
    "withExecutor",
    "withInterceptors",
    "withMaxInboundMessageSize",
    "withMaxOutboundMessageSize",
    "withOnReadyThreshold",
    "withOption",
    "withWaitForReady",
    "withoutWaitForReady",
];
const SERVER_BASE_SUFFIX: &str = "ImplBase";
const ASYNC_SERVICE: &str = "AsyncService";
const BIND_SERVICE: &str = "bindService";
const GRPC_CLASS_PATTERN: &str = r"\b([A-Z][A-Za-z0-9_]*)Grpc\b";
/// `class <Name> <header> {`: the header holds `extends` / `implements`.
const CLASS_HEADER_PATTERN: &str = r"\bclass\s+([A-Za-z_][A-Za-z0-9_]*)([^{;]*)\{";
const TYPE_TOKEN_PATTERN: &str = r"[A-Za-z_][A-Za-z0-9_.]*";

struct JavaGrpcRules {
    /// `S` of every `<S>Grpc` class named in the file (imports included).
    grpc_classes: HashSet<String>,
    /// Types of injected clients, as written.
    injected: HashSet<String>,
}

impl JavaGrpcRules {
    fn new(code: &str, tree: &Tree) -> Self {
        let grpc_classes = regex(&GRPC_CLASS, GRPC_CLASS_PATTERN)
            .captures_iter(code)
            .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
            .collect();
        Self {
            grpc_classes,
            injected: grpc_interfaces::injected(tree, code),
        }
    }

    /// `S` of `<S>Grpc`, with the Java package if it is written.
    fn grpc_class(qualifier: &str) -> Option<&str> {
        qualifier
            .strip_suffix(GRPC_CLASS_SUFFIX)
            .filter(|s| !simple_name(s).is_empty())
    }

    /// `S` of a stub class name `<S>BlockingStub` / `<S>Stub` / ...
    fn stub_class(name: &str) -> Option<&str> {
        STUB_SUFFIXES
            .iter()
            .find_map(|suffix| name.strip_suffix(suffix))
            .filter(|s| !s.is_empty())
    }

    /// `S` of a superclass or interface implementing a server.
    fn server_base(&self, base: &str) -> Option<String> {
        let base = base.split('<').next()?.trim();
        let (qualifier, name) = split_member(base).unwrap_or(("", base));
        if let Some(service) = Self::grpc_class(qualifier) {
            let class = simple_name(service);
            let own_base = name
                .strip_suffix(SERVER_BASE_SUFFIX)
                .is_some_and(|own| own == class || class.strip_prefix(MUTINY) == Some(own));
            return (own_base || name == ASYNC_SERVICE).then(|| service.to_string());
        }
        let service = name.strip_suffix(SERVER_BASE_SUFFIX)?;
        [service.to_string(), format!("{MUTINY}{service}")]
            .into_iter()
            .find(|class| self.grpc_classes.contains(class))
    }

    /// `S` of a generated stub class.
    fn stub_service(&self, ty: &str) -> Option<String> {
        let (qualifier, name) = split_member(ty).unwrap_or(("", ty));
        let stub_of = Self::stub_class(name)?;
        match Self::grpc_class(qualifier) {
            Some(service) => (stub_of == simple_name(service)).then(|| service.to_string()),
            None => self
                .grpc_classes
                .contains(stub_of)
                .then(|| stub_of.to_string()),
        }
    }
}

impl GrpcStubRules for JavaGrpcRules {
    fn constructor_service(&self, expr: &str) -> Option<String> {
        let mut expr = expr.trim();
        loop {
            let callee = strip_call(expr);
            if callee == expr {
                return None;
            }
            let (qualifier, method) = split_member(callee)?;
            if self.is_stub_option(method) {
                expr = qualifier;
                continue;
            }
            let kind = method.strip_prefix(CONSTRUCTOR_PREFIX)?;
            if kind != MUTINY_STUB && !STUB_SUFFIXES.contains(&kind) {
                return None;
            }
            return Self::grpc_class(qualifier).map(str::to_string);
        }
    }

    fn type_service(&self, ty: &str) -> Option<String> {
        let ty = ty.trim();
        let interface = || self.injected.get(ty).map(|ty| format!("{INTERFACE}{ty}"));
        self.stub_service(ty).or_else(interface)
    }

    fn server_call_service(&self, callee: &str) -> Option<String> {
        let (qualifier, method) = split_member(callee)?;
        (method == BIND_SERVICE)
            .then(|| Self::grpc_class(qualifier).map(str::to_string))
            .flatten()
    }

    fn is_stub_option(&self, method: &str) -> bool {
        STUB_OPTIONS.contains(&method)
    }

    fn implicit_member(&self) -> bool {
        true
    }
}

/// gRPC producers and consumers of one Java file.
pub fn identify_message_edges(
    calls: &[ParsedCallStatement],
    assignments: &HashMap<AssignmentKey, Assignment>,
    (code, tree): (&str, &Tree),
    file_path: &str,
) -> Vec<Sited<MessageEdge>> {
    if code.contains(GENERATED) {
        return vec![];
    }
    let rules = JavaGrpcRules::new(code, tree);
    let servers = grpc_interfaces::servers(tree, code, file_path);
    let mut edges: Vec<_> = servers.into_iter().map(Sited::from).collect();
    if rules.grpc_classes.is_empty() && rules.injected.is_empty() {
        return grpc_stubs::finish(edges);
    }
    let calls = [calls, &referenced_calls(calls)].concat();
    edges.extend(grpc_stubs::edges(&rules, &calls, assignments, file_path));
    let servers = server_edges(&rules, code, file_path);
    edges.extend(servers.into_iter().map(Sited::from));
    grpc_stubs::finish(edges)
}

/// The call `stub.find()` for each argument `stub::find`, in the place of the call that gets it.
fn referenced_calls(calls: &[ParsedCallStatement]) -> Vec<ParsedCallStatement> {
    let of_call = |call: &ParsedCallStatement| {
        let methods = call.metadata.arguments.iter().filter_map(|argument| {
            let (receiver, method) = argument.value.rsplit_once("::")?;
            let is_name = method.chars().all(|c| c.is_alphanumeric() || c == '_');
            is_name.then(|| format!("{receiver}.{method}()"))
        });
        let calls = methods.map(|function_name| ParsedCallStatement {
            metadata: CallStatement {
                function_name,
                arguments: vec![],
                ..call.metadata.clone()
            },
            ..call.clone()
        });
        calls.collect::<Vec<_>>()
    };
    calls.iter().flat_map(of_call).collect()
}

/// One consumer per (class, service) whose header extends or implements a server base.
fn server_edges(rules: &JavaGrpcRules, code: &str, file_path: &str) -> Vec<MessageEdge> {
    let mut edges = Vec::new();
    for class in regex(&CLASS_HEADER, CLASS_HEADER_PATTERN).captures_iter(code) {
        let (Some(name), Some(header)) = (class.get(1), class.get(2)) else {
            continue;
        };
        let services: BTreeSet<String> = regex(&TYPE_TOKEN, TYPE_TOKEN_PATTERN)
            .find_iter(header.as_str())
            .filter_map(|token| rules.server_base(token.as_str()))
            .collect();
        edges.extend(services.into_iter().map(|service| {
            let class = name.as_str().to_string();
            grpc_stubs::edge(
                MessageRole::Consumer,
                service,
                class,
                String::new(),
                vec![],
                file_path,
            )
        }));
    }
    edges
}

static GRPC_CLASS: OnceLock<Regex> = OnceLock::new();
static CLASS_HEADER: OnceLock<Regex> = OnceLock::new();
static TYPE_TOKEN: OnceLock<Regex> = OnceLock::new();

fn regex(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("static gRPC pattern"))
}
