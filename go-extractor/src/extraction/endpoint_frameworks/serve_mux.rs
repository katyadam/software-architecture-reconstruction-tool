use models::HttpMethod;
use tree_sitter::Node;

use crate::extraction::shared::{
    evaluate_expression_node, node_text, operands, parse_http_method_value, selector_name,
    split_method_and_path,
};

use super::shared::{
    SERVE_MUX_PARAMETER_TYPES, call_arguments, infer_method_from_handler, is_router_parameter,
    is_serve_mux_receiver, looks_like_http_path, normalized_handler, router_variable,
};
use super::{EndpointIdentificationStrategy, EndpointMatch, ExtractParams};

pub(super) struct ServeMuxHandleStrategy;
pub(super) struct ServeMuxHandleFuncStrategy;

impl EndpointIdentificationStrategy for ServeMuxHandleStrategy {
    fn identify(&self, params: &ExtractParams<'_>) -> Option<EndpointMatch> {
        let function_node = params.node.child_by_field_name("function")?;
        if selector_name(function_node, params.code)? != "Handle" {
            return None;
        }
        if !is_serve_mux_receiver(
            function_node,
            params.code,
            params.assignments,
            params.imports,
        ) && !is_router_parameter(function_node, params, SERVE_MUX_PARAMETER_TYPES)
        {
            return None;
        }

        let arguments = call_arguments(params.node);
        if arguments.len() < 2 {
            return None;
        }

        let path = evaluate_expression_node(arguments[0], params.code, params.globals);
        if !looks_like_http_path(&path) {
            return None;
        }

        let handler = normalized_handler(arguments[1], params.code);
        Some(EndpointMatch {
            method: infer_method_from_handler(&handler),
            path,
            handler,
            router: router_variable(function_node, params),
        })
    }
}

impl EndpointIdentificationStrategy for ServeMuxHandleFuncStrategy {
    fn identify(&self, params: &ExtractParams<'_>) -> Option<EndpointMatch> {
        let function_node = params.node.child_by_field_name("function")?;
        if selector_name(function_node, params.code)? != "HandleFunc" {
            return None;
        }
        if !is_serve_mux_receiver(
            function_node,
            params.code,
            params.assignments,
            params.imports,
        ) && !is_router_parameter(function_node, params, SERVE_MUX_PARAMETER_TYPES)
        {
            return None;
        }

        let arguments = call_arguments(params.node);
        if arguments.len() < 2 {
            return None;
        }

        let resolved = evaluate_expression_node(arguments[0], params.code, params.globals);
        let (method, pattern) = split_method_and_path(&resolved)
            .unwrap_or_else(|| (any_method(arguments[1], params.code), resolved.clone()));
        // `shop.example.com/items`; if it is no literal, an unknown first part looks the same.
        let is_literal = arguments[0].kind().ends_with("string_literal");
        let start = pattern.find('/').filter(|_| is_literal);
        let path = pattern[start.unwrap_or(0)..].to_string();
        if pattern == resolved && !looks_like_http_path(&path) {
            return None;
        }
        Some(EndpointMatch {
            method,
            path,
            handler: normalized_handler(arguments[1], params.code),
            router: router_variable(function_node, params),
        })
    }
}

/// One method of a route for any method, as other frameworks have: the one that the handler
/// asks for with `r.Method != http.MethodPost`, if the file has its code, else by its name.
fn any_method(handler: Node, code: &str) -> HttpMethod {
    let is_closure = handler.kind() == "func_literal";
    let text = node_text(handler, code).trim_end_matches(')');
    // `logged(s.items)`
    let name = text.rsplit(['.', '(']).next().filter(|_| !is_closure);
    let file = std::iter::successors(Some(handler), Node::parent).last();
    let is_handler = |f: &Node| {
        let own = f.child_by_field_name("name").map(|n| node_text(n, code));
        *f == handler || own.is_some() && own == name
    };
    let functions = file.map(operands).unwrap_or_default().into_iter();
    let mut bodies = functions.chain([handler]).filter(is_handler);
    let asked = bodies.find_map(|body| {
        let (_, method) = node_text(body, code).split_once(".Method != ")?;
        parse_http_method_value(method.split([' ', ')']).next()?)
    });
    asked.unwrap_or_else(|| infer_method_from_handler(name.unwrap_or_default()))
}
