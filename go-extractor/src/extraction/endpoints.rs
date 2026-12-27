use std::collections::{HashMap, HashSet};

use models::{
    Assignment, AssignmentKey, Callable, Endpoint, HttpMethod, Import, Namespace,
    ParsedCallStatement, ParsedCallable, Scope,
};
use statix::strings::hash_text;
use tree_sitter::Node;

use super::endpoint_frameworks::{
    ClosureRouter, EndpointMatch, ExtractParams, closure_routers, strategies,
};
use super::ir::callable_signature;
use super::package_constants::{OuterNames, hides};
use super::package_routers::makes_router;
use super::shared::{
    SYNTHETIC_HANDLER_PREFIX, format_http_method, lookup_callable, node_text, scope_bindings,
    walk_named,
};

/// Assignments of a file, with those it reads from `outer`.
pub(super) struct Names<'a> {
    pub assignments: &'a HashMap<AssignmentKey, Assignment>,
    pub outer: &'a OuterNames,
}

impl Names<'_> {
    /// Function signature -> the names of its own that hide an outer one, bound to themselves.
    fn hiding(&self) -> HashMap<String, HashMap<String, String>> {
        let mut hiding: HashMap<String, HashMap<String, String>> = HashMap::new();
        for key in self.assignments.keys() {
            let name = &key.variable_name;
            if let Scope::Function(signature) = &key.scope
                && hides(self.outer, name)
            {
                let own = hiding.entry(signature.clone()).or_default();
                own.insert(name.clone(), name.clone());
            }
        }
        hiding
    }

    /// What the file itself assigns: an outer constant named like a router is not its origin.
    fn own(&self) -> HashMap<AssignmentKey, Assignment> {
        let own = |(key, a): &(&AssignmentKey, &Assignment)| match key.scope {
            Scope::Global => !self.outer.contains_key(&key.variable_name) || makes_router(&a.value),
            _ => a.value != key.variable_name,
        };
        let pairs = self.assignments.iter().filter(own);
        pairs.map(|(k, a)| (k.clone(), a.clone())).collect()
    }
}

pub(super) fn collect_endpoints(
    root: Node,
    code: &str,
    file_path: &str,
    names: &Names,
    imports: &[Import],
    callable_lookup: &HashMap<String, Callable>,
    call_statements: &[ParsedCallStatement],
) -> (Vec<Endpoint>, Vec<ParsedCallable>) {
    let globals = scope_bindings(names.assignments, &Scope::Global);
    let hiding = names.hiding();
    let assignments = &names.own();
    let closures = closure_routers(call_statements, imports);
    let mut synthetic_callables = Vec::new();
    let mut synthetic_hashes = HashSet::new();
    let mut endpoints = Vec::new();

    walk_named(root, &mut |node| {
        if node.kind() != "call_expression" {
            return;
        }

        let own = enclosing_declaration(node)
            .filter(|_| !hiding.is_empty())
            .and_then(|function| hiding.get(&callable_signature(function, code)))
            .map(|own| globals.clone().into_iter().chain(own.clone()).collect());
        if let Some(endpoint) = endpoint_from_call(
            node,
            code,
            file_path,
            own.as_ref().unwrap_or(&globals),
            assignments,
            imports,
            &closures,
            callable_lookup,
            &mut synthetic_callables,
            &mut synthetic_hashes,
        ) {
            endpoints.push(endpoint);
        }
    });

    (endpoints, synthetic_callables)
}

fn endpoint_from_call(
    node: Node,
    code: &str,
    file_path: &str,
    globals: &HashMap<String, String>,
    assignments: &HashMap<AssignmentKey, Assignment>,
    imports: &[Import],
    closures: &[ClosureRouter<'_>],
    callable_lookup: &HashMap<String, Callable>,
    synthetic_callables: &mut Vec<ParsedCallable>,
    synthetic_hashes: &mut HashSet<String>,
) -> Option<Endpoint> {
    let params = ExtractParams {
        node,
        code,
        globals,
        assignments,
        imports,
        closures,
    };
    for strategy in strategies() {
        if let Some(endpoint) = strategy.identify(&params) {
            return Some(build_endpoint(
                file_path,
                endpoint,
                enclosing_function(node, code),
                callable_lookup,
                synthetic_callables,
                synthetic_hashes,
            ));
        }
    }

    None
}

/// Name of the nearest enclosing function or method declaration; closures are skipped.
fn enclosing_function(node: Node, code: &str) -> Option<String> {
    enclosing_declaration(node)?
        .child_by_field_name("name")
        .map(|name| node_text(name, code).to_string())
}

fn enclosing_declaration(node: Node<'_>) -> Option<Node<'_>> {
    std::iter::successors(node.parent(), |n| n.parent())
        .find(|n| matches!(n.kind(), "function_declaration" | "method_declaration"))
}

fn build_endpoint(
    file_path: &str,
    endpoint: EndpointMatch,
    enclosing_function: Option<String>,
    callable_lookup: &HashMap<String, Callable>,
    synthetic_callables: &mut Vec<ParsedCallable>,
    synthetic_hashes: &mut HashSet<String>,
) -> Endpoint {
    let callable = resolve_handler_callable(
        file_path,
        &endpoint.handler,
        &endpoint.path,
        &endpoint.method,
        callable_lookup,
        synthetic_callables,
        synthetic_hashes,
    );
    Endpoint {
        function_name: callable.signature.clone(),
        function_hash: callable.hash,
        http_method: endpoint.method,
        parameters: vec![],
        uri: endpoint.path,
        file_path: file_path.to_string(),
        router_variable: endpoint.router,
        enclosing_function,
        ..Default::default()
    }
}

fn resolve_handler_callable(
    file_path: &str,
    handler_expr: &str,
    uri: &str,
    method: &HttpMethod,
    callable_lookup: &HashMap<String, Callable>,
    synthetic_callables: &mut Vec<ParsedCallable>,
    synthetic_hashes: &mut HashSet<String>,
) -> Callable {
    if let Some(actual) = lookup_callable(handler_expr, callable_lookup) {
        return actual;
    }

    let signature = format!(
        "{SYNTHETIC_HANDLER_PREFIX}{} {}",
        format_http_method(method),
        uri
    );
    let hash = hash_text(&format!("{file_path}::{signature}::{handler_expr}"));
    if synthetic_hashes.insert(hash.clone()) {
        synthetic_callables.push(ParsedCallable {
            metadata: Callable {
                name: handler_expr.to_string(),
                signature: signature.clone(),
                namespace: Namespace::Module(file_path.to_string()),
                parameters: vec![],
                return_type: None,
                is_async: false,
                is_constructor: false,
                hash: hash.clone(),
                file_path: file_path.to_string(),
            },
            ast: models::ir::ast::CallableAst {
                statements: vec![],
                nested: vec![],
                start: 0,
            },
        });
    }

    Callable {
        name: signature.clone(),
        signature,
        namespace: Namespace::Module(file_path.to_string()),
        parameters: vec![],
        return_type: None,
        is_async: false,
        is_constructor: false,
        hash,
        file_path: file_path.to_string(),
    }
}
