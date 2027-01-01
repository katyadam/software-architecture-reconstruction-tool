use std::collections::HashMap;

use models::{
    DestinationField, MessageDestinationKind, MessageEdge, MessageRole, Scope, UnresolvedField,
    configuration::ServiceDescription,
    ir::{
        ast::Expr,
        origins::{Element, Site, join_sites},
        project::{ProjectIR, TypedFileRecord},
    },
    placeholders::OPEN,
};
use statix::{
    callables::IndexedCallables,
    env_lookup::{ENV_READ, EnvLookup},
    strings::unquote,
};

use crate::pipeline::pass3::{
    callers::call_sites::Callers,
    environment::{
        env_lookups::with_defaults,
        file_env::{ConstantsEnv, Env, build_file_env},
        pass_module::PerFileModuleConsts,
        settings_fields::is_unknown,
    },
    language_backend::evaluation_for,
    messages::{
        destination::final_destination, files::MessageFiles,
        similar_names::resolve_from_env_by_attr,
    },
    values::{
        definitions::{SourceTexts, definition, initializer_default, is_local},
        evaluations::Evaluations,
        path_values::PathValues,
    },
};

const SELF_ATTRIBUTE_PREFIX: &str = "self.";
pub(crate) const INITIALIZER_FUNCTION_PREFIX: &str = "__init__(";
pub(super) const ATTRIBUTE_SEPARATOR: char = '.';

/// Resolves all message edges using project-wide and per-file constant environments.
pub(crate) fn evaluate_message_edges(
    project_ir: &ProjectIR,
    external_constants: &HashMap<String, String>,
    per_file_attrs: &HashMap<String, HashMap<String, String>>,
    per_file_module_consts: &PerFileModuleConsts,
    services: &[ServiceDescription],
) -> (Vec<MessageEdge>, Vec<Site>) {
    let constants_env = ConstantsEnv::new(&project_ir.constants, external_constants);
    let resolver = Resolver::new(project_ir, external_constants);
    let global_callables = IndexedCallables::new(&project_ir.callable_map);
    let (attrs, consts) = (per_file_attrs, per_file_module_consts);
    let env_of = |file: &TypedFileRecord| {
        with_defaults(
            build_file_env(file, project_ir, &constants_env, attrs, consts),
            file,
            &constants_env.lookups,
        )
    };
    let callers = Callers::new(project_ir);
    let files = &project_ir.files;
    let given = (external_constants, services);
    let evaluations = Evaluations::new(files, &global_callables, &env_of, given, true);
    let files = MessageFiles {
        project_ir,
        resolver: &resolver,
        env_of: &env_of,
        evaluations: &evaluations,
        calls_of: &|callee, language| callers.calls_of(callee, language),
    };

    let with_edges = project_ir.files.iter();
    let with_edges = with_edges.filter(|f| !f.raw_message_edges.is_empty());
    join_sites(with_edges.flat_map(|file| {
        let mut opened = files.open(file);
        let edges = file.raw_message_edges.iter().map(|edge| {
            let found = opened.with_values(edge).into_iter();
            let found = found.map(|(edge, origins)| {
                let edge = evaluate_single_edge(&edge, file, &opened.env, &resolver);
                (edge, origins)
            });
            Element::alone(&file.file_path, found.collect())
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
            known_part: None,
        });
        // What is known in part is so, whatever the names in its source stand for.
        let part = edge.unresolved(field).filter(|u| u.known_part.is_some());
        let mark = part.map_or(mark.clone(), |part| {
            let known_part = part.known_part.clone();
            mark.or(Some(part.clone()))
                .map(|mark| UnresolvedField { known_part, ..mark })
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
    let destination = final_destination(edge, &resolved);
    let destination_kind = match edge.role {
        MessageRole::Producer
            if !matches!(
                edge.destination_kind,
                MessageDestinationKind::Topic | MessageDestinationKind::GrpcService
            ) =>
        {
            if resolved
                .exchange
                .as_ref()
                .is_some_and(|value| !value.is_empty())
            {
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
pub(crate) struct Resolved {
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
pub(crate) struct Resolver<'a> {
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
        if let Some(value) = env_lookup_in(raw, file).and_then(|lookup| lookup.known_value(env)) {
            return Resolved::known(value);
        }
        if let Some(source) = evaluation_for(file.language).and_then(|e| e.value_source(raw)) {
            return self.resolve(&source, file, env);
        }
        // An expression without a known value, see `MessageFiles::close`.
        if raw.starts_with('{') && raw.ends_with('}') {
            return Resolved::unknown(raw.to_string(), raw);
        }
        let cleaned = statix::strings::clean_python_string(raw.trim());
        if cleaned.is_empty() {
            return Resolved::known(cleaned);
        }

        if is_unknown(env, &cleaned) {
            return Resolved::unknown(cleaned.clone(), &cleaned);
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

/// Converts statically evaluable expressions into strings.
pub(super) fn expr_to_string(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Literal(value) => Some(value.clone()),
        Expr::Var(value) => Some(value.clone()),
        Expr::Concat(left, right) => Some(expr_to_string(left)? + &expr_to_string(right)?),
        Expr::Joined { vals } => vals.iter().map(expr_to_string).collect::<Option<String>>(),
        _ => None,
    }
}
