use std::collections::HashMap;

use models::{
    Argument, CallStatement, HttpMethod, Import, ParsedCallStatement, ParsedCallable, RestCall,
    Scope,
    ir::ast::{Expr, Stmt},
    ir::project::TypedFileRecord,
};

use super::client_receivers::{is_http_library, verb};
use super::evaluator::{Package, evaluate_call_text};
use super::imports::package_name;
use super::shared::{
    evaluate_expression_text, merged_scope_bindings_with_globals, parse_http_method_value,
};

struct IdentifyContext<'a> {
    file: &'a TypedFileRecord,
    call: &'a CallStatement,
    /// Whether the receiver is an HTTP client by its type.
    is_client: bool,
    resolved_scope: &'a HashMap<String, String>,
    package: Package<'a>,
}

trait RestCallIdentificationStrategy: Sync {
    fn identify(&self, ctx: &IdentifyContext<'_>) -> Option<RestCall>;
}

struct ExchangeStrategy;
struct NetHttpVerbStrategy;
struct ClientVerbStrategy;
struct NewRequestStrategy;

static EXCHANGE: ExchangeStrategy = ExchangeStrategy;
static NET_HTTP_VERB: NetHttpVerbStrategy = NetHttpVerbStrategy;
static CLIENT_VERB: ClientVerbStrategy = ClientVerbStrategy;
static NEW_REQUEST: NewRequestStrategy = NewRequestStrategy;
static IDENTIFICATION_STRATEGIES: &[&dyn RestCallIdentificationStrategy] =
    &[&EXCHANGE, &NET_HTTP_VERB, &CLIENT_VERB, &NEW_REQUEST];

pub(super) fn identify_restcall(
    file: &TypedFileRecord,
    parsed: &ParsedCallStatement,
    package: Package,
) -> Option<RestCall> {
    let call = &parsed.metadata;
    let scope = call
        .enclosing_function_name
        .as_ref()
        .map(|name| Scope::Function(name.clone()))
        .unwrap_or(Scope::Global);
    let mut resolved_scope =
        merged_scope_bindings_with_globals(&file.assignments, &scope, package.globals);
    add_receiver_field_aliases(call, package.globals, &mut resolved_scope);
    add_constructor_receiver_field_aliases(call, package, &mut resolved_scope);
    let client_calls = &file.declared_types.client_calls;
    let ctx = IdentifyContext {
        file,
        call,
        is_client: client_calls.contains(&super::at(parsed)),
        resolved_scope: &resolved_scope,
        package,
    };
    IDENTIFICATION_STRATEGIES
        .iter()
        .find_map(|strategy| strategy.identify(&ctx))
}

impl RestCallIdentificationStrategy for ExchangeStrategy {
    fn identify(&self, ctx: &IdentifyContext<'_>) -> Option<RestCall> {
        if !ctx.call.function_name.ends_with(".exchange") || ctx.call.arguments.len() < 4 {
            return None;
        }

        let service =
            resolve_argument_value(&ctx.call.arguments[1], ctx.resolved_scope, ctx.package);
        let method = parse_http_method_value(&resolve_argument_value(
            &ctx.call.arguments[2],
            ctx.resolved_scope,
            ctx.package,
        ))?;
        let path = resolve_argument_value(&ctx.call.arguments[3], ctx.resolved_scope, ctx.package);
        let target_uri = if service.starts_with("http://") || service.starts_with("https://") {
            format!("{}{}", service.trim_end_matches('/'), path)
        } else {
            format!("http://{}{}", service, path)
        };
        Some(build_restcall(ctx.file, ctx.call, method, target_uri))
    }
}

impl RestCallIdentificationStrategy for NetHttpVerbStrategy {
    fn identify(&self, ctx: &IdentifyContext<'_>) -> Option<RestCall> {
        let (_, name) = ctx.call.function_name.rsplit_once('.')?;
        let is_function = matches!(name, "Get" | "Head" | "Post" | "PostForm");
        direct_http_verb(name, verb(name).filter(|_| is_function)?, ctx)
    }
}

impl RestCallIdentificationStrategy for ClientVerbStrategy {
    fn identify(&self, ctx: &IdentifyContext<'_>) -> Option<RestCall> {
        let (receiver, name) = ctx.call.function_name.rsplit_once('.')?;
        client_http_verb(receiver, name, verb(name)?, ctx)
    }
}

impl RestCallIdentificationStrategy for NewRequestStrategy {
    fn identify(&self, ctx: &IdentifyContext<'_>) -> Option<RestCall> {
        if !is_net_http_call(&ctx.call.function_name, "NewRequest", ctx.file)
            && !is_net_http_call(&ctx.call.function_name, "NewRequestWithContext", ctx.file)
        {
            return None;
        }

        let method_index = usize::from(ctx.call.function_name.ends_with(".NewRequestWithContext"));
        let url_index = method_index + 1;
        if ctx.call.arguments.len() <= url_index {
            return None;
        }
        let method = parse_http_method_value(&resolve_argument_value(
            &ctx.call.arguments[method_index],
            ctx.resolved_scope,
            ctx.package,
        ))?;
        let target_uri = resolve_argument_value(
            &ctx.call.arguments[url_index],
            ctx.resolved_scope,
            ctx.package,
        );
        Some(build_restcall(ctx.file, ctx.call, method, target_uri))
    }
}

fn direct_http_verb(
    method_name: &str,
    http_method: HttpMethod,
    ctx: &IdentifyContext<'_>,
) -> Option<RestCall> {
    if !is_net_http_call(&ctx.call.function_name, method_name, ctx.file)
        || ctx.call.arguments.is_empty()
    {
        return None;
    }
    let target_uri =
        resolve_argument_value(&ctx.call.arguments[0], ctx.resolved_scope, ctx.package);
    Some(build_restcall(ctx.file, ctx.call, http_method, target_uri))
}

fn client_http_verb(
    receiver: &str,
    method_name: &str,
    http_method: HttpMethod,
    ctx: &IdentifyContext<'_>,
) -> Option<RestCall> {
    let url = ctx.call.arguments.first()?;
    // Without a known type the name decides.
    let is_named = || {
        let (file, scope) = (ctx.file, ctx.resolved_scope);
        matches!(method_name, "Get" | "Post")
            && is_http_client_receiver(receiver, scope)
            && !is_route_registration(file, ctx.call, &http_method, scope, ctx.package)
    };
    if !ctx.is_client && !is_named() {
        return None;
    }
    let target_uri = resolve_argument_value(url, ctx.resolved_scope, ctx.package);
    Some(build_restcall(ctx.file, ctx.call, http_method, target_uri))
}

fn is_net_http_call(function_name: &str, method: &str, file: &TypedFileRecord) -> bool {
    let Some((receiver, selector)) = function_name.rsplit_once('.') else {
        return false;
    };
    let is_library = |i: &Import| is_http_library(&i.orig_module) && package_name(i) == receiver;
    selector == method && (receiver == "http" || file.imports.iter().any(is_library))
}

fn is_http_client_receiver(receiver: &str, scope: &HashMap<String, String>) -> bool {
    let receiver_name = receiver
        .trim_end_matches(".R()")
        .rsplit('.')
        .next()
        .unwrap_or(receiver)
        .to_ascii_lowercase();
    if matches!(
        receiver_name.as_str(),
        "client" | "restclient" | "httpclient" | "apiclient" | "defaultclient"
    ) {
        return true;
    }

    scope.get(receiver).is_some_and(|origin| {
        origin.contains("http.Client")
            || origin.contains("resty.New(")
            || origin.contains("retryablehttp.NewClient(")
    })
}

fn is_route_registration(
    file: &TypedFileRecord,
    call: &CallStatement,
    method: &HttpMethod,
    scope: &HashMap<String, String>,
    package: Package,
) -> bool {
    if call.arguments.len() != 2 {
        return false;
    }

    let uri = resolve_argument_value(&call.arguments[0], scope, package);
    file.endpoints
        .iter()
        .any(|endpoint| endpoint.http_method == *method && endpoint.uri == uri)
}

fn add_receiver_field_aliases(
    call: &CallStatement,
    package_globals: &HashMap<String, String>,
    resolved_scope: &mut HashMap<String, String>,
) {
    let Some(signature) = call.enclosing_function_name.as_deref() else {
        return;
    };
    let Some(class_name) = call.enclosing_class_name.as_deref() else {
        return;
    };
    let Some(receiver_name) = parse_receiver_name(signature) else {
        return;
    };

    for (key, value) in package_globals {
        let Some((root, field)) = key.split_once('.') else {
            continue;
        };
        let Some(root_value) = package_globals.get(root) else {
            continue;
        };
        if !matches_receiver_instance(root_value, class_name) {
            continue;
        }
        resolved_scope
            .entry(format!("{receiver_name}.{field}"))
            .or_insert_with(|| value.clone());
    }
}

fn add_constructor_receiver_field_aliases(
    call: &CallStatement,
    package: Package,
    resolved_scope: &mut HashMap<String, String>,
) {
    let Some(signature) = call.enclosing_function_name.as_deref() else {
        return;
    };
    let Some(class_name) = call.enclosing_class_name.as_deref() else {
        return;
    };
    let Some(receiver_name) = parse_receiver_name(signature) else {
        return;
    };

    for (field, value) in constructor_field_aliases(class_name, package) {
        let field = format!("{receiver_name}.{field}");
        // A parameter of the constructor is not the variable of that name here.
        let is_name_here = resolved_scope.contains_key(&value);
        let value = if is_name_here { field.clone() } else { value };
        resolved_scope.entry(field).or_insert(value);
    }
}

fn constructor_field_aliases(class_name: &str, package: Package) -> Vec<(String, String)> {
    package
        .callables
        .iter()
        .filter(|callable| callable_returns_class(callable, class_name))
        .find_map(|callable| evaluate_constructor_fields(callable, package))
        .unwrap_or_default()
}

fn callable_returns_class(callable: &ParsedCallable, class_name: &str) -> bool {
    callable
        .metadata
        .return_type
        .as_deref()
        .is_some_and(|return_type| return_type.contains(class_name))
        || callable
            .ast
            .statements
            .iter()
            .any(|statement| returned_struct_matches_class(statement, class_name))
}

fn returned_struct_matches_class(statement: &Stmt, class_name: &str) -> bool {
    match statement {
        Stmt::Return(Expr::StructLiteral { type_name, .. }) => type_name
            .as_deref()
            .is_some_and(|type_name| type_name.trim_start_matches('&') == class_name),
        _ => false,
    }
}

fn evaluate_constructor_fields(
    callable: &ParsedCallable,
    package: Package,
) -> Option<Vec<(String, String)>> {
    let mut env = package.globals.clone();
    let mut struct_bindings = HashMap::<String, Vec<(String, Expr)>>::new();

    for statement in &callable.ast.statements {
        match statement {
            Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value } => {
                if let Expr::StructLiteral { fields, .. } = value {
                    struct_bindings.insert(name.clone(), fields.clone());
                } else if let Some(value) = resolve_expr_value(value, package, &env) {
                    env.insert(name.clone(), value);
                }
            }
            Stmt::Return(value) => {
                return struct_literal_fields(value, package, &env, &struct_bindings);
            }
            _ => {}
        }
    }

    None
}

fn struct_literal_fields(
    value: &Expr,
    package: Package,
    env: &HashMap<String, String>,
    struct_bindings: &HashMap<String, Vec<(String, Expr)>>,
) -> Option<Vec<(String, String)>> {
    match value {
        Expr::StructLiteral { fields, .. } => Some(
            fields
                .iter()
                .filter_map(|(field, expr)| {
                    resolve_expr_value(expr, package, env).map(|value| (field.clone(), value))
                })
                .collect(),
        ),
        Expr::Var(name) => struct_bindings.get(name).map(|fields| {
            fields
                .iter()
                .filter_map(|(field, expr)| {
                    resolve_expr_value(expr, package, env).map(|value| (field.clone(), value))
                })
                .collect()
        }),
        _ => None,
    }
}

fn resolve_expr_value(
    expr: &Expr,
    package: Package,
    env: &HashMap<String, String>,
) -> Option<String> {
    let rendered = render_expr(expr)?;
    Some(
        evaluate_call_text(&rendered, package, env)
            .unwrap_or_else(|| evaluate_expression_text(&rendered, env)),
    )
}

fn render_expr(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Literal(value) => Some(value.clone()),
        Expr::Var(name) => Some(name.clone()),
        Expr::Concat(left, right) => Some(format!("{}{}", render_expr(left)?, render_expr(right)?)),
        Expr::StructLiteral { .. } => None,
        Expr::Call {
            name,
            receiver,
            args,
        } => {
            let mut rendered = String::new();
            if let Some(receiver) = receiver {
                rendered.push_str(&render_expr(receiver)?);
                rendered.push('.');
            }
            rendered.push_str(name);
            rendered.push('(');
            rendered.push_str(
                &args
                    .iter()
                    .map(render_expr)
                    .collect::<Option<Vec<_>>>()?
                    .join(", "),
            );
            rendered.push(')');
            Some(rendered)
        }
        Expr::Empty => None,
        Expr::Joined { vals } => vals.first().and_then(render_expr),
        Expr::Attr { object, field } => Some(format!("{}.{}", render_expr(object)?, field)),
    }
}

fn parse_receiver_name(signature: &str) -> Option<&str> {
    let receiver = signature
        .strip_prefix("func")?
        .trim_start()
        .strip_prefix('(')?
        .split_once(')')?
        .0
        .trim();
    receiver.split_whitespace().next()
}

fn matches_receiver_instance(instance: &str, class_name: &str) -> bool {
    instance.contains(&format!("*{class_name}"))
        || instance.contains(&format!("&{class_name}"))
        || instance.contains(&format!("{class_name}{{"))
        || instance.contains(&format!("New{class_name}("))
}

fn build_restcall(
    file: &TypedFileRecord,
    call: &CallStatement,
    http_method: HttpMethod,
    target_uri: String,
) -> RestCall {
    RestCall {
        function_name: call
            .enclosing_function_name
            .clone()
            .unwrap_or_else(|| call.function_name.clone()),
        function_hash: call.enclosing_function_hash.clone().unwrap_or_default(),
        call_arguments: call.arguments.clone(),
        http_method,
        target_uri,
        file_path: file.file_path.clone(),
        source_span: call.source_span.clone(),
        uri_parts: vec![],
    }
}

fn resolve_argument_value(
    argument: &Argument,
    scope: &HashMap<String, String>,
    package: Package,
) -> String {
    let resolved = evaluate_expression_text(&argument.value, scope);
    evaluate_call_text(&resolved, package, scope).unwrap_or(resolved)
}
