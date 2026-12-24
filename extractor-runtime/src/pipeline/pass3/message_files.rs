//! The message edges of a file with the values that their variables can have.

use models::{
    DestinationField, MessageDestinationKind, MessageEdge, ParsedCallStatement, ParsedCallable,
    ir::project::{ProjectIR, Sited, TypedFileRecord},
};
use statix::{callables::IndexedCallables, expr::text_default, objects::Object, strings::unquote};
use std::collections::HashMap;

use crate::{
    language_rules::rules,
    pipeline::pass3::{
        callables::FileEvaluation,
        callers::{bindings_at, calls_of},
        definitions::declares,
        env::Env,
        evaluations::Evaluations,
        local_values::{has_locals, reads_locals, reads_objects, with_local_values},
        message_edges::{Resolver, env_lookup_in, resolve_fields},
    },
};

/// What the evaluation of the edges of any file needs.
pub(super) struct MessageFiles<'a> {
    pub project_ir: &'a ProjectIR,
    pub resolver: &'a Resolver<'a>,
    pub callables: &'a IndexedCallables<'a>,
    pub env_of: &'a dyn Fn(&TypedFileRecord) -> Env,
    pub evaluations: &'a Evaluations<'a>,
}

/// One file with the values of its names.
pub(super) struct MessageFile<'a> {
    files: &'a MessageFiles<'a>,
    file: &'a TypedFileRecord,
    pub env: Env,
    evaluation: Option<FileEvaluation<'a>>,
    /// What each function of an edge sees of the objects that it can run on.
    objects: HashMap<String, Vec<Object>>,
}

impl<'a> MessageFiles<'a> {
    pub fn open(&'a self, file: &'a TypedFileRecord) -> MessageFile<'a> {
        let functions = file
            .raw_message_edges
            .iter()
            .map(|e| e.function_hash.as_str());
        let objects = self
            .evaluations
            .objects_of(file, &functions.collect::<Vec<_>>());
        let mut edges = file.raw_message_edges.iter();
        let reads = |edge: &Sited<MessageEdge>| {
            let objects = objects.get(&edge.function_hash);
            objects.is_some_and(|objects| reads_objects(edge, objects))
        };
        let evaluates = reads_locals(file) || edges.any(reads);
        MessageFile {
            objects,
            ..self.open_with(file, evaluates)
        }
    }

    fn open_with(&'a self, file: &'a TypedFileRecord, evaluates: bool) -> MessageFile<'a> {
        let env = (self.env_of)(file);
        let evaluation = evaluates
            .then(|| {
                let files = &self.project_ir.files;
                FileEvaluation::new(file, self.callables, env.clone(), true, files)
            })
            .flatten();
        MessageFile {
            files: self,
            file,
            env,
            evaluation,
            objects: HashMap::new(),
        }
    }
}

impl MessageFile<'_> {
    /// `edge` once for each combination of values that its names can have, for each object that its
    /// function can run on.
    pub fn with_values(&mut self, edge: &Sited<MessageEdge>) -> Vec<MessageEdge> {
        let objects = self.objects.get(&edge.function_hash).cloned();
        let objects = objects.unwrap_or_else(|| vec![Object::new()]);
        let mut found: Vec<_> = objects
            .iter()
            .flat_map(|object| self.with_object(edge, object))
            .collect();
        // The default of a parameter is a possible value, also if each object got another one.
        if reads_objects(edge, &objects) {
            let defaults = self.with_object(edge, &Object::new()).into_iter();
            let is_open = |e: &_| has_locals(e, self.file) || reads_objects(e, &objects);
            found.extend(defaults.filter(|e| !is_open(e)));
            found.extend(self.setting_like(edge));
        }
        let mut edges = Vec::new();
        for edge in found {
            if !edges.contains(&edge) {
                edges.push(edge);
            }
        }
        edges
    }

    /// `edge` if a field reads like a setting without a known value. Other code can make an object
    /// with that one, so the edge stays, marked as unresolved.
    fn setting_like(&self, edge: &MessageEdge) -> Option<MessageEdge> {
        let resolved = resolve_fields(edge, self.file, &self.env, self.files.resolver);
        let is_lookup = |text: &str| env_lookup_in(text, self.file).is_some();
        let mut unknown = resolved.unresolved.iter();
        unknown
            .any(|u| u.guess || resolved.field(u.field).is_some_and(is_lookup))
            .then(|| edge.clone())
    }

    /// With the defaults of the parameters, and with the arguments of each call of the function.
    fn with_object(&mut self, edge: &Sited<MessageEdge>, object: &Object) -> Vec<MessageEdge> {
        let mut edges = self.with_values_in(edge, &edge.function_hash, object);
        if edges == [edge.item.clone()] {
            return edges;
        }
        let mut callables = self.file.callables.iter();
        let function = callables.find(|c| c.metadata.hash == edge.function_hash);
        let has_default = |c: &&ParsedCallable| {
            let mut parameters = c.metadata.parameters.iter();
            parameters.any(|p| text_default(p).is_some())
        };
        // ponytail: a parameter without a default gets no values from callers; drop the filter
        // for wrappers in general.
        let Some(function) = function.filter(has_default) else {
            return edges;
        };
        for variant in self.called_variants(function, edge) {
            let Some(evaluation) = &mut self.evaluation else {
                break;
            };
            let key = evaluation.add_variant(&edge.function_hash, variant);
            for called in self.with_values_in(edge, &key, object) {
                if !has_locals(&called, self.file) && !edges.contains(&called) {
                    edges.push(called);
                }
            }
        }
        edges
    }

    /// `function_hash`: names the function, or a variant of it.
    fn with_values_in(
        &self,
        edge: &Sited<MessageEdge>,
        function_hash: &str,
        object: &Object,
    ) -> Vec<MessageEdge> {
        let MessageFiles {
            project_ir,
            resolver,
            ..
        } = self.files;
        let is_value = |name: &str, text: &str| {
            env_lookup_in(text, self.file).is_none()
                && !resolver.sources.contain(name, text, self.file, project_ir)
        };
        match &self.evaluation {
            Some(evaluation) => {
                let function = (function_hash, object);
                with_local_values(edge, function, self.file, evaluation, is_value)
            }
            None => vec![edge.item.clone()],
        }
    }

    /// `function` once for each call of it, with the passed values as defaults.
    fn called_variants(
        &self,
        function: &ParsedCallable,
        edge: &MessageEdge,
    ) -> Vec<ParsedCallable> {
        let files = self.files.project_ir.files.iter();
        let same_language = files.filter(|f| f.language == self.file.language);
        // Not the payload.
        let matters = |name: &str| {
            let mut fields = DestinationField::ALL.into_iter();
            let mut parameters = function.metadata.parameters.iter();
            fields.any(|field| edge.field(field) == Some(name))
                || parameters.any(|p| p.name == name && text_default(p).is_some())
        };
        let mut variants = Vec::new();
        for file in same_language {
            let mut caller = None;
            for call in calls_of(&function.metadata, file, self.files.project_ir) {
                let rules = rules(file.language);
                let Some(passed) = rules.passed_arguments(&function.metadata, &call.metadata)
                else {
                    continue;
                };
                let mut called = vec![function.clone()];
                for (parameter, source) in passed.into_iter().filter(|(p, _)| matters(p)) {
                    let values = match unquote(&source) {
                        _ if source.is_empty() => vec![source],
                        Some(text) => vec![text.to_string()],
                        None => caller
                            .get_or_insert_with(|| self.files.open_with(file, true))
                            .argument_values(source, call, edge),
                    };
                    called = with_argument(called, &parameter, &values);
                }
                variants.extend(called);
            }
        }
        variants
    }

    /// The known values of `source`, an argument of `call` in this file. None for an expression
    /// that is no name or lookup: the resolver would take a part of it for the whole.
    fn argument_values(
        &self,
        source: String,
        call: &ParsedCallStatement,
        edge: &MessageEdge,
    ) -> Vec<String> {
        // A name that the caller binds has no known value if it is still there.
        let is_known = |topic: &str| {
            let root = topic.split('.').next().unwrap_or(topic);
            unquote(topic).is_some()
                || env_lookup_in(topic, self.file).is_some()
                || declares(root, self.file) && bindings_at(root, &call.metadata, self.file) == 0
        };
        let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
        if !source.chars().all(in_name) && env_lookup_in(&source, self.file).is_none() {
            return vec![];
        }
        let caller = &call.metadata;
        let edge = MessageEdge {
            destination_kind: MessageDestinationKind::Topic,
            topic: Some(source),
            queue: None,
            exchange: None,
            routing_key: None,
            function_name: caller.enclosing_function_name.clone().unwrap_or_default(),
            function_hash: caller.enclosing_function_hash.clone().unwrap_or_default(),
            file_path: self.file.file_path.clone(),
            ..edge.clone()
        };
        let edge = Sited::at(call, edge);
        let edges = self.with_values_in(&edge, &edge.function_hash, &Object::new());
        let edges = edges.into_iter();
        edges
            .filter(|edge| edge.topic.as_deref().is_some_and(is_known))
            .map(|edge| resolve_fields(&edge, self.file, &self.env, self.files.resolver))
            .filter(|edge| edge.unresolved(DestinationField::Topic).is_none())
            .filter_map(|edge| edge.topic)
            .collect()
    }
}

/// `variants` with each of `values` as the default of `parameter`, with none if it has no known
/// value. Which values of two arguments belong together is not known.
fn with_argument(
    variants: Vec<ParsedCallable>,
    parameter: &str,
    values: &[String],
) -> Vec<ParsedCallable> {
    let values: Vec<Option<String>> = match values {
        [_, _, ..] if variants.len() > 1 => vec![None],
        [] => vec![None],
        known => known.iter().map(|v| Some(format!("\"{v}\""))).collect(),
    };
    let with = |variant: &ParsedCallable, value: &Option<String>| {
        let mut variant = variant.clone();
        for p in &mut variant.metadata.parameters {
            if p.name == parameter {
                p.initial_value = value.clone();
            }
        }
        variant
    };
    let pairs = variants
        .iter()
        .flat_map(|v| values.iter().map(|value| with(v, value)));
    pairs.collect()
}
