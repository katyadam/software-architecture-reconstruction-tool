use std::{cmp::Reverse, collections::HashMap};

use models::{
    MessageDestinationKind, MessageEdge, MessageRole, Scope,
    ir::{
        ast::Expr,
        project::{ProjectIR, TypedFileRecord},
    },
};

use statix::{
    env_lookup::{ENV_READ, EnvLookup, is_env_key},
    strings::unquote,
};

use crate::pipeline::pass3::{
    env::{Env, build_constants_env, build_file_env},
    language_backend::evaluation_for,
    pass_module::PerFileModuleConsts,
};

const DESTINATION_SEPARATOR: &str = ":";
const SELF_ATTRIBUTE_PREFIX: &str = "self.";
const INITIALIZER_FUNCTION_PREFIX: &str = "__init__(";
const CONDITIONAL_FALLBACK_SEPARATOR: &str = " else ";
const ATTRIBUTE_SEPARATOR: char = '.';
const SERVICE_PATH_SEPARATORS: &[char] = &['/', '\\', '-', '_'];
const ENVIRONMENT_NAME_SEPARATOR: &str = "_";

/// Resolves all message edges using project-wide and per-file constant environments.
pub(super) fn evaluate_message_edges(
    project_ir: &ProjectIR,
    external_constants: &HashMap<String, String>,
    per_file_attrs: &HashMap<String, HashMap<String, String>>,
    per_file_module_consts: &PerFileModuleConsts,
) -> Vec<MessageEdge> {
    let constants_env = build_constants_env(&project_ir.constants, external_constants);

    project_ir
        .files
        .iter()
        .filter(|f| !f.raw_message_edges.is_empty())
        .flat_map(|file| {
            let file_env = build_file_env(
                file,
                project_ir,
                &constants_env,
                per_file_attrs,
                per_file_module_consts,
            );
            file.raw_message_edges
                .iter()
                .map(|edge| evaluate_single_edge(edge, file, &file_env))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Resolves an edge's fields and derives its final destination from its role and transport data.
fn evaluate_single_edge(edge: &MessageEdge, file: &TypedFileRecord, env: &Env) -> MessageEdge {
    let exchange = edge
        .exchange
        .as_ref()
        .map(|value| resolve_value(value, file, env));
    let topic = edge
        .topic
        .as_ref()
        .map(|value| resolve_value(value, file, env));
    let routing_key = edge
        .routing_key
        .as_ref()
        .map(|value| resolve_value(value, file, env));
    let queue = edge
        .queue
        .as_ref()
        .map(|value| resolve_value(value, file, env));
    let handler = edge
        .handler
        .as_ref()
        .map(|value| resolve_value(value, file, env));

    // Without a resolved field the raw destination stays, minus a literal's quotes.
    let raw_destination = unquote(&edge.destination).unwrap_or(&edge.destination);
    let destination = match edge.role {
        MessageRole::Producer => match (&exchange, &routing_key) {
            _ if matches!(edge.destination_kind, MessageDestinationKind::Topic) => {
                topic.clone().unwrap_or_else(|| raw_destination.to_string())
            }
            (Some(exchange), Some(routing_key)) if !exchange.is_empty() => {
                format!("{exchange}{DESTINATION_SEPARATOR}{routing_key}")
            }
            (_, Some(routing_key)) => routing_key.clone(),
            (Some(exchange), _) => exchange.clone(),
            _ => raw_destination.to_string(),
        },
        MessageRole::Binding => match (&exchange, &routing_key) {
            (Some(exchange), Some(routing_key)) if !exchange.is_empty() => {
                format!("{exchange}{DESTINATION_SEPARATOR}{routing_key}")
            }
            _ => topic
                .clone()
                .or_else(|| queue.clone())
                .unwrap_or_else(|| raw_destination.to_string()),
        },
        MessageRole::Consumer | MessageRole::QueueDeclaration | MessageRole::TopicDeclaration => {
            topic
                .clone()
                .or_else(|| queue.clone())
                .unwrap_or_else(|| raw_destination.to_string())
        }
    };

    let destination_kind = match edge.role {
        MessageRole::Producer
            if !matches!(
                edge.destination_kind,
                MessageDestinationKind::Topic | MessageDestinationKind::GrpcService
            ) =>
        {
            if exchange.as_ref().is_some_and(|value| !value.is_empty()) {
                MessageDestinationKind::ExchangeRoutingKey
            } else {
                MessageDestinationKind::Queue
            }
        }
        _ => edge.destination_kind.clone(),
    };

    MessageEdge {
        destination_kind,
        ..edge.clone_with_resolved_destination(
            destination,
            topic,
            exchange,
            routing_key,
            queue,
            handler,
        )
    }
}

/// A destination field after resolution.
pub(super) struct Resolved {
    pub text: String,
    /// The text is a literal or a deployed value, not just the best text there is.
    pub known: bool,
}

impl Resolved {
    fn known(text: String) -> Self {
        Self { text, known: true }
    }

    fn unknown(text: String) -> Self {
        Self { text, known: false }
    }
}

fn resolve_value(raw: &str, file: &TypedFileRecord, env: &Env) -> String {
    resolve(raw, file, env).text
}

/// Resolves a value through the supported sources in precedence order.
/// A string literal is the value itself and is never looked up (#172).
pub(super) fn resolve(raw: &str, file: &TypedFileRecord, env: &Env) -> Resolved {
    if let Some(literal) = unquote(raw.trim()) {
        return Resolved::known(literal.to_string());
    }
    if let Some(value) = env_lookup_in(raw, file).and_then(|lookup| lookup.value(env)) {
        return Resolved::known(value);
    }
    let cleaned = statix::strings::clean_python_string(raw.trim());
    if cleaned.is_empty() {
        return Resolved::unknown(cleaned);
    }

    let by_name = |text: String| resolve_declared(&cleaned, text, file, env);
    resolve_from_env(&cleaned, env)
        .map(by_name)
        .or_else(|| resolve_self_attr(&cleaned, file, env))
        // Extractors may reduce a lookup to the bare name.
        .or_else(|| EnvLookup::of(&cleaned).value(env).map(Resolved::known))
        .or_else(|| resolve_from_env_by_attr(&cleaned, &file.file_path, env).map(by_name))
        .or_else(|| resolve_conditional_fallback(&cleaned, file, env))
        .unwrap_or_else(|| Resolved::unknown(cleaned.clone()))
}

/// `text` is what `name` is declared as. An environment lookup there takes the value of
/// the service that reads it, which may not be the one that declares it (#140).
fn resolve_declared(name: &str, text: String, file: &TypedFileRecord, env: &Env) -> Resolved {
    let Some(lookup) = env_lookup_in(&text, file) else {
        return Resolved::unknown(text);
    };
    if let Some(value) = lookup.value(env) {
        return Resolved::known(value);
    }
    let default = env
        .contains_key(ENV_READ)
        .then(|| initializer_default(name, file))
        .flatten();
    Resolved::unknown(default.unwrap_or(text))
}

fn env_lookup_in(text: &str, file: &TypedFileRecord) -> Option<EnvLookup> {
    evaluation_for(file.language)?.env_lookup(text)
}

/// Literal default of the initializer parameter `name`, if all initializers agree.
fn initializer_default(name: &str, file: &TypedFileRecord) -> Option<String> {
    let mut defaults = file
        .callables
        .iter()
        .filter(|c| c.metadata.name.starts_with(INITIALIZER_FUNCTION_PREFIX))
        .flat_map(|c| &c.metadata.parameters)
        .filter(|p| p.name == name)
        .map(|p| unquote(p.initial_value.as_deref()?));
    let first = defaults.next()??;
    defaults
        .all(|other| other == Some(first))
        .then(|| first.to_string())
}

/// Resolves `self.*` references assigned in the class initializer.
fn resolve_self_attr(raw: &str, file: &TypedFileRecord, env: &Env) -> Option<Resolved> {
    if !raw.starts_with(SELF_ATTRIBUTE_PREFIX) {
        return None;
    }

    // Several initializers may set it: lowest signature, never map order (#101).
    file.assignments
        .iter()
        .filter(|(key, _)| key.variable_name == raw)
        .filter_map(|(key, assignment)| match &key.scope {
            Scope::Function(name) if name.starts_with(INITIALIZER_FUNCTION_PREFIX) => {
                Some((name, assignment))
            }
            _ => None,
        })
        .min_by_key(|(name, _)| *name)
        .map(|(_, assignment)| resolve(&assignment.value, file, env))
}

/// Extracts and resolves the fallback branch of a conditional expression.
fn resolve_conditional_fallback(raw: &str, file: &TypedFileRecord, env: &Env) -> Option<Resolved> {
    let (_condition, fallback) = raw.split_once(CONDITIONAL_FALLBACK_SEPARATOR)?;
    Some(resolve(fallback, file, env))
}

/// Resolves an exact name from the evaluated environment.
fn resolve_from_env(raw: &str, env: &Env) -> Option<String> {
    let (_, expr) = env.get(raw)?;
    expr_to_string(expr)
}

/// Resolves an attribute by matching environment names and preferring the local service.
fn resolve_from_env_by_attr(raw: &str, file_path: &str, env: &Env) -> Option<String> {
    let attr = raw
        .rsplit(ATTRIBUTE_SEPARATOR)
        .next()
        .unwrap_or(raw)
        .to_ascii_uppercase();
    if attr.is_empty() {
        return None;
    }

    let mut candidates = env
        .iter()
        .filter(|(name, _)| !is_env_key(name))
        .filter_map(|(name, (_, expr))| {
            let upper_name = name.to_ascii_uppercase();
            if upper_name == attr
                || upper_name.ends_with(&format!("{ENVIRONMENT_NAME_SEPARATOR}{attr}"))
            {
                expr_to_string(expr).map(|value| (name.as_str(), value))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();

    if candidates.is_empty() {
        return None;
    }

    // Exact name first, then the local service, then name: never map order (#157).
    candidates.sort_by_cached_key(|(name, _)| {
        (
            !name.eq_ignore_ascii_case(&attr),
            Reverse(service_name_score(name, file_path)),
            *name,
        )
    });

    candidates.into_iter().next().map(|(_, value)| value)
}

/// Scores how strongly an environment name matches the service path.
fn service_name_score(env_name: &str, file_path: &str) -> usize {
    let env_name = env_name.to_ascii_lowercase();
    file_path
        .split(SERVICE_PATH_SEPARATORS)
        .filter(|part| part.len() > 2 && env_name.contains(&part.to_ascii_lowercase()))
        .count()
}

/// Converts statically evaluable expressions into strings.
fn expr_to_string(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Literal(value) => Some(value.clone()),
        Expr::Var(value) => Some(value.clone()),
        Expr::Concat(left, right) => {
            let left = expr_to_string(left)?;
            let right = expr_to_string(right)?;
            Some(format!("{left}{right}"))
        }
        Expr::Joined { vals } => vals.iter().map(expr_to_string).collect::<Option<String>>(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> Env {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), (None, Expr::Literal(v.to_string()))))
            .collect()
    }

    #[test]
    fn env_by_attr_prefers_exact_name_over_suffix() {
        let pairs = [
            ("MODEL_CONTROL_TOPIC", "model"),
            ("CONTROL_TOPIC", "control"),
            ("DATA_CONTROL_TOPIC", "data"),
        ];
        for _ in 0..50 {
            let got = resolve_from_env_by_attr(
                "settings.CONTROL_TOPIC",
                "backend/automl/views/datasources.py",
                &env_of(&pairs),
            );
            assert_eq!(got.as_deref(), Some("control"));
        }
    }

    #[test]
    fn env_by_attr_breaks_suffix_ties_by_name() {
        let pairs = [
            ("MODEL_CONTROL_TOPIC", "model"),
            ("DATA_CONTROL_TOPIC", "data"),
        ];
        for _ in 0..50 {
            let got = resolve_from_env_by_attr("settings.CONTROL_TOPIC", "a/b.py", &env_of(&pairs));
            assert_eq!(got.as_deref(), Some("data"));
        }
    }

    #[test]
    fn env_by_attr_exact_name_beats_local_service_score() {
        // FEDERATED_CONTROL_TOPIC scores 1 on this path; the exact name still wins.
        let pairs = [
            ("FEDERATED_CONTROL_TOPIC", "local"),
            ("CONTROL_TOPIC", "control"),
        ];
        for _ in 0..50 {
            let got = resolve_from_env_by_attr(
                "settings.CONTROL_TOPIC",
                "federated/automl/views.py",
                &env_of(&pairs),
            );
            assert_eq!(got.as_deref(), Some("control"));
        }
    }
}
