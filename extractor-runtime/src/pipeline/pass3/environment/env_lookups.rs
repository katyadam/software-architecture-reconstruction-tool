//! Binds the environment variables each file reads, by the service that runs it (#140).
//!
//! Values go into the per-file attributes under `statix::env_lookup` keys, where the
//! symbolic evaluation and the message pass find them.

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
};

use env_scraper::ScopedEnv;
use models::ir::{
    ast::Expr,
    language::Language,
    project::{ProjectIR, TypedFileRecord},
};
use statix::env_lookup::{
    ENV_READ, ENV_SHARED, EnvLookup, EnvUse, field_of_key, hole, is_env_key, key, unknown_key,
};

use crate::pipeline::pass3::{
    environment::{
        file_env::{ConstantsEnv, Env, build_file_env},
        pass_attr::PerFileAttrMap,
        pass_module::PerFileModuleConsts,
        settings_fields::bind_deployed,
    },
    language_backend::evaluation_for,
    messages::edges::Resolver,
};

/// Variable name -> value, `None` when it is set to an unknown value.
type Variables = BTreeMap<String, Option<String>>;

/// Adds the deployed values to `attrs`. Does nothing unless `scraped` knows the
/// deployment. Names of the user's `external_constants` win over it.
pub fn bind(
    attrs: &mut PerFileAttrMap,
    project_ir: &ProjectIR,
    external_constants: &HashMap<String, String>,
    scraped: &ScopedEnv,
) {
    if scraped.deployment().is_empty() {
        return;
    }
    let user: Variables = external_constants
        .iter()
        .filter(|(name, _)| !scraped.contains(name))
        .map(|(name, value)| (name.clone(), Some(value.clone())))
        .collect();
    // Files of one directory read the same values.
    let mut by_dir: HashMap<&str, (Variables, BTreeSet<&str>)> = HashMap::new();
    for file in &project_ir.files {
        let path = file.file_path.as_str();
        // Shared code runs in several services: even a default may be wrong there.
        if scraped.deployment().service_of(path).is_none() {
            let bucket = attrs.entry(file.file_path.clone()).or_default();
            bucket.insert(ENV_SHARED.to_string(), String::new());
            continue;
        }
        let dir = path.rsplit_once(['/', '\\']).map_or("", |(dir, _)| dir);
        let (variables, stand_ins) = by_dir.entry(dir).or_insert_with(|| {
            let mut own: Variables = scraped.lookups(path).into_iter().collect();
            own.extend(user.clone());
            (own, scraped.stand_ins(path))
        });
        let bucket = attrs.entry(file.file_path.clone()).or_default();
        bucket.insert(ENV_READ.to_string(), String::new());
        set(bucket, variables);
        for name in stand_ins.iter() {
            bucket.insert(statix::env_lookup::stand_in_key(name), String::new());
        }
    }
    let mut launched = launched(attrs, project_ir, external_constants, scraped);
    for file in &project_ir.files {
        let service = scraped.deployment().service_of(&file.file_path);
        if let Some(variables) = service.and_then(|s| launched.get_mut(&s)) {
            variables.retain(|name, _| !user.contains_key(name));
            set(attrs.entry(file.file_path.clone()).or_default(), variables);
        }
    }
}

/// Whether two files read the same environment.
pub(super) fn same_environment(attrs: &PerFileAttrMap, a: &str, b: &str) -> bool {
    let environment = |file: &str| -> BTreeMap<&str, &str> {
        let own = attrs.get(file).into_iter().flatten();
        own.filter(|(name, _)| is_env_key(name) && field_of_key(name).is_none())
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect()
    };
    a == b || environment(a) == environment(b)
}

/// `attrs` as they are without a deployment. `None` if none was read.
pub(super) fn without_environment(attrs: &PerFileAttrMap) -> Option<PerFileAttrMap> {
    let read = attrs.values().any(|own| own.contains_key(ENV_READ));
    read.then(|| {
        let mut attrs = attrs.clone();
        for own in attrs.values_mut() {
            own.retain(|name, _| !is_env_key(name));
        }
        attrs
    })
}

fn set(bucket: &mut HashMap<String, String>, variables: &Variables) {
    for (name, value) in variables {
        bucket.remove(&key(name));
        bucket.remove(&unknown_key(name));
        bucket.remove(&statix::env_lookup::stand_in_key(name));
        match value {
            Some(value) => bucket.insert(key(name), value.clone()),
            None => bucket.insert(unknown_key(name), String::new()),
        };
    }
}

/// Values that code sets for the containers it launches, per service that runs in them.
/// Such a service has no manifest and reads at least half of the container's variables.
fn launched(
    attrs: &PerFileAttrMap,
    project_ir: &ProjectIR,
    external_constants: &HashMap<String, String>,
    scraped: &ScopedEnv,
) -> HashMap<usize, Variables> {
    let deployment = scraped.deployment();
    let mut readers: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut launchers = Vec::new();
    for file in &project_ir.files {
        let env_use = env_use(file);
        let service = deployment.service_of(&file.file_path);
        if let Some(reader) = service.filter(|s| !deployment.has_manifest(*s)) {
            readers.entry(reader).or_default().extend(env_use.reads);
        }
        if !env_use.containers.is_empty() {
            launchers.push((file, service, env_use.containers));
        }
    }
    let mut out: HashMap<usize, Variables> = HashMap::new();
    if launchers.is_empty() {
        return out;
    }
    let constants = ConstantsEnv::new(&project_ir.constants, external_constants);
    let no_module = PerFileModuleConsts::default();
    let resolver = Resolver::new(project_ir, external_constants);
    for (file, launcher, containers) in launchers {
        let env = build_file_env(file, project_ir, &constants, attrs, &no_module);
        for container in &containers {
            for (reader, reads) in &readers {
                let read: Vec<_> = container
                    .iter()
                    .filter(|(n, _)| reads.contains(n))
                    .collect();
                if Some(*reader) == launcher || read.len() * 2 < container.len() {
                    continue;
                }
                let variables = out.entry(*reader).or_default();
                for (name, expression) in read {
                    let resolved = resolver.resolve(expression, file, &env);
                    let value = resolved.unknown.is_none().then_some(resolved.text);
                    add(variables, name, value);
                }
            }
        }
    }
    out
}

/// The lookups that constants are declared as. Every file has the constants of the project, so
/// each text is parsed once.
#[derive(Default)]
pub(crate) struct Lookups(RefCell<HashMap<Language, HashMap<String, Option<EnvLookup>>>>);

impl Lookups {
    fn of(&self, text: &str, language: Language) -> Option<EnvLookup> {
        let evaluator = evaluation_for(language)?;
        if !evaluator.mentions_env(text) {
            return None;
        }
        let mut known = self.0.borrow_mut();
        let known = known.entry(language).or_default();
        if let Some(lookup) = known.get(text) {
            return lookup.clone();
        }
        let lookup = evaluator.env_lookup(text);
        known.insert(text.to_string(), lookup.clone());
        lookup
    }
}

/// Binds constants that are declared as a lookup, and fields that are one, to the value `file`
/// reads.
pub(super) fn resolve_constants(env: &mut Env, file: &TypedFileRecord, lookups: &Lookups) {
    bind_deployed(env);
    if env.contains_key(ENV_READ) {
        bind_lookups(env, file, lookups);
    }
}

/// `env` where constants that are declared as a lookup have the default in the code, if no
/// deployment was read.
pub(crate) fn with_defaults(mut env: Env, file: &TypedFileRecord, lookups: &Lookups) -> Env {
    bind_lookups(&mut env, file, lookups);
    env
}

fn bind_lookups(env: &mut Env, file: &TypedFileRecord, lookups: &Lookups) {
    let resolved: Vec<(String, String)> = env
        .iter()
        .filter_map(|(name, (_, expr))| match expr {
            Expr::Literal(text) => Some((
                name.clone(),
                lookups.of(text, file.language)?.known_value(env)?,
            )),
            _ => None,
        })
        .collect();
    for (name, value) in resolved {
        env.insert(name, (Some("String".to_string()), Expr::Literal(value)));
    }
}

/// Constants that are declared as a lookup without a known value become a hole, like the lookup
/// itself in a URL: `{os.environ["BASE"]}` (#327). Those with a default in the code keep their
/// text.
pub(crate) fn mark_unknown(env: &mut Env, file: &TypedFileRecord, lookups: &Lookups) {
    let is_unknown = |text: &str| {
        let lookup = lookups.of(text, file.language);
        lookup.is_some_and(|lookup| !lookup.has_default())
    };
    for (_, value) in env.values_mut() {
        if let Expr::Literal(text) = value
            && is_unknown(text)
        {
            *text = hole(text);
        }
    }
}

/// Two values for one name make it unknown.
fn add(variables: &mut Variables, name: &str, value: Option<String>) {
    match variables.get_mut(name) {
        Some(known) if *known == value => {}
        Some(known) => *known = None,
        None => {
            variables.insert(name.to_string(), value);
        }
    }
}

/// Read from disk: the records keep no container descriptions.
fn env_use(file: &TypedFileRecord) -> EnvUse {
    let evaluator = evaluation_for(file.language);
    let code = std::fs::read_to_string(&file.file_path);
    evaluator
        .zip(code.ok())
        .map(|(evaluator, code)| evaluator.env_use(&code))
        .unwrap_or_default()
}
