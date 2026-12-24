use std::{cmp::Reverse, collections::HashMap};

use models::{
    DestinationField, MessageDestinationKind, MessageEdge, MessageRole, Scope, UnresolvedField,
    ir::{
        ast::Expr,
        origins::{Site, Variant, join_sites},
        project::{ProjectIR, TypedFileRecord},
    },
    placeholders::OPEN,
};
use statix::{
    callables::IndexedCallables,
    env_lookup::{ENV_READ, EnvLookup, is_env_key},
    strings::unquote,
};

use crate::pipeline::pass3::{
    definitions::{SourceTexts, definition, initializer_default, is_local},
    env::{ConstantsEnv, Env, build_file_env},
    evaluations::Evaluations,
    language_backend::evaluation_for,
    message_files::MessageFiles,
    pass_module::PerFileModuleConsts,
    path_values::PathValues,
};

const DESTINATION_SEPARATOR: &str = ":";
const SELF_ATTRIBUTE_PREFIX: &str = "self.";
pub(super) const INITIALIZER_FUNCTION_PREFIX: &str = "__init__(";
const ATTRIBUTE_SEPARATOR: char = '.';
const SERVICE_PATH_SEPARATORS: &[char] = &['/', '\\', '-', '_'];
const ENVIRONMENT_NAME_SEPARATOR: &str = "_";

/// Resolves all message edges using project-wide and per-file constant environments.
pub(super) fn evaluate_message_edges(
    project_ir: &ProjectIR,
    external_constants: &HashMap<String, String>,
    per_file_attrs: &HashMap<String, HashMap<String, String>>,
    per_file_module_consts: &PerFileModuleConsts,
) -> (Vec<MessageEdge>, Vec<Site>) {
    let constants_env = ConstantsEnv::new(&project_ir.constants, external_constants);
    let resolver = Resolver::new(project_ir, external_constants);
    let global_callables = IndexedCallables::new(&project_ir.callable_map);
    let (attrs, consts) = (per_file_attrs, per_file_module_consts);
    let env_of =
        |file: &TypedFileRecord| build_file_env(file, project_ir, &constants_env, attrs, consts);
    let files = &project_ir.files;
    let evaluations = Evaluations::new(files, &global_callables, &env_of, external_constants, true);
    let files = MessageFiles {
        project_ir,
        resolver: &resolver,
        callables: &global_callables,
        env_of: &env_of,
        evaluations: &evaluations,
    };

    let with_edges = project_ir.files.iter();
    let with_edges = with_edges.filter(|f| !f.raw_message_edges.is_empty());
    join_sites(with_edges.flat_map(|file| {
        let mut opened = files.open(file);
        let edges = file.raw_message_edges.iter().map(|edge| {
            let found = opened.with_values(edge).into_iter();
            let found = found.map(|(edge, origins)| {
                let edge = evaluate_single_edge(&edge, file, &opened.env, &resolver);
                let is_known = edge.unresolved.is_empty();
                (edge, Variant { origins, is_known })
            });
            (file.file_path.clone(), found.collect())
        });
        edges.collect::<Vec<_>>()
    }))
}

/// `edge` with its fields resolved, each marked if its value is not known.
pub(super) fn resolve_fields(
    edge: &MessageEdge,
    file: &TypedFileRecord,
    env: &Env,
    resolver: &Resolver<'_>,
) -> MessageEdge {
    let mut out = edge.clone();
    for field in DestinationField::ALL {
        let Some(raw) = edge.field(field) else {
            continue;
        };
        let own = match is_local(raw, edge, file) {
            true => None,
            false => resolver.values.eval_own(raw.trim(), file),
        };
        let resolved = own
            .map(Resolved::known)
            .unwrap_or_else(|| resolver.resolve(raw, file, env));
        // The placeholder step decides later whether this is a value.
        let open = resolved.text.starts_with(OPEN) && resolved.text.ends_with('}');
        let unknown = resolved.unknown.or_else(|| open.then(|| raw.to_string()));
        let mark = unknown.map(|name| UnresolvedField {
            field,
            definition: edge
                .unresolved(field)
                .and_then(|u| u.definition.clone())
                .or_else(|| definition(&name, edge, file, resolver.project_ir)),
            guess: resolved.guess,
        });
        *out.field_mut(field) = Some(resolved.text);
        out.mark(field, mark);
    }
    out.handler = edge
        .handler
        .as_ref()
        .map(|raw| resolver.resolve(raw, file, env).text);
    out
}

/// Resolves an edge's fields and derives its final destination from its role and transport data.
fn evaluate_single_edge(
    edge: &MessageEdge,
    file: &TypedFileRecord,
    env: &Env,
    resolver: &Resolver<'_>,
) -> MessageEdge {
    let resolved = resolve_fields(edge, file, env, resolver);
    let (topic, queue) = (&resolved.topic, &resolved.queue);
    let (exchange, routing_key) = (&resolved.exchange, &resolved.routing_key);

    // Without a resolved field the raw destination stays, minus a literal's quotes.
    let raw_destination = unquote(&edge.destination).unwrap_or(&edge.destination);
    let destination = match edge.role {
        MessageRole::Producer => match (exchange, routing_key) {
            _ if matches!(edge.destination_kind, MessageDestinationKind::Topic) => {
                topic.clone().unwrap_or_else(|| raw_destination.to_string())
            }
            (Some(exchange), Some(routing_key)) if !exchange.is_empty() => {
                format!("{exchange}{DESTINATION_SEPARATOR}{routing_key}")
            }
            (_, Some(routing_key)) => routing_key.clone(),
            (Some(exchange), _) => exchange.clone(),
            _ => queue
                .clone()
                .filter(|_| resolved.unresolved(DestinationField::Queue).is_none())
                .unwrap_or_else(|| raw_destination.to_string()),
        },
        MessageRole::Binding => match (exchange, routing_key) {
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
        destination,
        ..resolved
    }
}

/// A destination field after resolution.
pub(super) struct Resolved {
    pub text: String,
    /// The name or expression that gave no known value; `text` is only the best there is.
    pub unknown: Option<String>,
    /// `text` is the value of a constant that only has a similar name.
    pub guess: bool,
}

impl Resolved {
    fn known(text: String) -> Self {
        Self {
            text,
            unknown: None,
            guess: false,
        }
    }

    fn unknown(text: String, name: &str) -> Self {
        Self {
            text,
            unknown: Some(name.to_string()),
            guess: false,
        }
    }
}

/// Resolves destination values against one project.
pub(super) struct Resolver<'a> {
    project_ir: &'a ProjectIR,
    /// Constants of languages with their own scoping.
    pub values: PathValues<'a>,
    pub sources: SourceTexts,
}

impl<'a> Resolver<'a> {
    pub fn new(project_ir: &'a ProjectIR, external_constants: &'a HashMap<String, String>) -> Self {
        Self {
            project_ir,
            values: PathValues::new(project_ir, external_constants, HashMap::new()),
            sources: SourceTexts::of(project_ir),
        }
    }

    /// Resolves a value through the supported sources in precedence order.
    /// A string literal is the value itself and is never looked up (#172).
    pub fn resolve(&self, raw: &str, file: &TypedFileRecord, env: &Env) -> Resolved {
        if let Some(literal) = unquote(raw.trim()) {
            return Resolved::known(literal.to_string());
        }
        if let Some(value) = env_lookup_in(raw, file).and_then(|lookup| lookup.value(env)) {
            return Resolved::known(value);
        }
        if let Some(source) = evaluation_for(file.language).and_then(|e| e.value_source(raw)) {
            return self.resolve(&source, file, env);
        }
        let cleaned = statix::strings::clean_python_string(raw.trim());
        if cleaned.is_empty() {
            return Resolved::known(cleaned);
        }

        let by_name = |text: String| self.resolve_declared(&cleaned, text, file, env);
        resolve_from_env(&cleaned, env)
            .map(by_name)
            .or_else(|| self.resolve_self_attr(&cleaned, file, env))
            // Extractors may reduce a lookup to the bare name.
            .or_else(|| EnvLookup::of(&cleaned).value(env).map(Resolved::known))
            .or_else(|| self.resolve_by_attr(&cleaned, file, env))
            .unwrap_or_else(|| Resolved::unknown(cleaned.clone(), &cleaned))
    }

    /// `text` is what `name` is declared as. An environment lookup there takes the value of
    /// the service that reads it, which may not be the one that declares it (#140).
    fn resolve_declared(
        &self,
        name: &str,
        text: String,
        file: &TypedFileRecord,
        env: &Env,
    ) -> Resolved {
        if let Some(lookup) = env_lookup_in(&text, file) {
            if let Some(value) = lookup.value(env) {
                return Resolved::known(value);
            }
            let default = env
                .contains_key(ENV_READ)
                .then(|| initializer_default(name, file))
                .flatten();
            return match default {
                Some(default) => Resolved::known(default),
                None => Resolved::unknown(text, name),
            };
        }
        match self.sources.contain(name, &text, file, self.project_ir) {
            true => Resolved::unknown(text, name),
            false => Resolved::known(text),
        }
    }

    /// A constant with the attribute's own name is its value; one that only ends in that
    /// name is a guess.
    fn resolve_by_attr(&self, raw: &str, file: &TypedFileRecord, env: &Env) -> Option<Resolved> {
        let (exact, text) = resolve_from_env_by_attr(raw, &file.file_path, env)?;
        let resolved = self.resolve_declared(raw, text, file, env);
        Some(match exact || resolved.unknown.is_some() {
            true => resolved,
            false => Resolved {
                guess: true,
                ..Resolved::unknown(resolved.text, raw)
            },
        })
    }

    /// Resolves `self.*` references assigned in the class initializer.
    fn resolve_self_attr(&self, raw: &str, file: &TypedFileRecord, env: &Env) -> Option<Resolved> {
        if !raw.starts_with(SELF_ATTRIBUTE_PREFIX) {
            return None;
        }

        // `self.x = x if x else self.x` says nothing about its own value.
        let reads_itself = |value: &str| {
            let name = |c: char| c.is_alphanumeric() || c == '_' || c == ATTRIBUTE_SEPARATOR;
            value.split(|c| !name(c)).any(|word| word == raw)
        };
        // Several initializers may set it: lowest signature, never map order (#101).
        file.assignments
            .iter()
            .filter(|(key, a)| key.variable_name == raw && !reads_itself(&a.value))
            .filter_map(|(key, assignment)| match &key.scope {
                Scope::Function(name) if name.starts_with(INITIALIZER_FUNCTION_PREFIX) => {
                    Some((name, assignment))
                }
                _ => None,
            })
            .min_by_key(|(name, _)| *name)
            .map(|(_, assignment)| self.resolve(&assignment.value, file, env))
    }
}

pub(super) fn env_lookup_in(text: &str, file: &TypedFileRecord) -> Option<EnvLookup> {
    evaluation_for(file.language)?.env_lookup(text)
}

/// Resolves an exact name from the evaluated environment.
fn resolve_from_env(raw: &str, env: &Env) -> Option<String> {
    let (_, expr) = env.get(raw)?;
    expr_to_string(expr)
}

/// Resolves an attribute by matching environment names and preferring the local service.
/// Also tells whether the name is the attribute's own, not one that only ends in it.
fn resolve_from_env_by_attr(raw: &str, file_path: &str, env: &Env) -> Option<(bool, String)> {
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

    let (name, value) = candidates.into_iter().next()?;
    Some((name.eq_ignore_ascii_case(&attr), value))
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
            assert_eq!(got, Some((true, "control".to_string())));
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
            assert_eq!(got, Some((false, "data".to_string())));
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
            assert_eq!(got, Some((true, "control".to_string())));
        }
    }
}
