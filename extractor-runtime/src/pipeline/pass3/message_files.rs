//! The message edges of a file with the values that their variables can have.

use models::{
    DestinationField, MessageEdge, ParsedCallStatement, ParsedCallable,
    ir::{
        ast::Expr,
        project::{ProjectIR, Sited, TypedFileRecord},
    },
};
use statix::{callables::IndexedCallables, expr::text_default, objects::Object, strings::unquote};
use std::collections::HashMap;

use crate::{
    language_rules::rules,
    pipeline::pass3::{
        callables::FileEvaluation,
        callers::{bindings_at, calls_of},
        definitions::declares,
        destination_fields::{fields_of, is_read, is_source, sent_from, with_fields},
        env::Env,
        evaluations::Evaluations,
        local_values::{has_locals, is_call, reads_locals, reads_objects, with_local_values},
        message_edges::{Resolver, env_lookup_in, resolve_fields},
    },
};

/// Most functions that pass a destination on to each other.
const MAX_WRAPPERS: usize = 4;

/// File and hash.
type FunctionId = (String, String);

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
            .flat_map(|object| self.with_object(edge, object, &[]))
            .collect();
        // The default of a parameter is a possible value, also if each object got another one.
        if reads_objects(edge, &objects) {
            let defaults = self.with_object(edge, &Object::new(), &[]).into_iter();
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
    /// `around`: the functions whose calls are followed already.
    fn with_object(
        &mut self,
        edge: &Sited<MessageEdge>,
        object: &Object,
        around: &[FunctionId],
    ) -> Vec<MessageEdge> {
        let mut edges = self.with_values_in(edge, &edge.function_hash, object);
        // With its helper calls bound.
        let evaluation = self.evaluation.as_ref();
        let Some(function) = evaluation.and_then(|e| e.function(&edge.function_hash)) else {
            return edges;
        };
        let parameters = &function.metadata.parameters;
        let is_changed = edges != [edge.item.clone()];
        let is_wrapper = parameters
            .iter()
            .any(|p| self.is_origin(&p.name, edge) || is_changed && text_default(p).is_some());
        let id = (self.file.file_path.clone(), edge.function_hash.clone());
        if !is_wrapper || around.len() == MAX_WRAPPERS || around.contains(&id) {
            return edges;
        }
        let is_open = |edge: &MessageEdge, file| {
            has_locals(edge, file) || parameters.iter().any(|p| is_read(&p.name, edge))
        };
        let around = [around, &[id]].concat();
        let mut called = Vec::new();
        for (variant, origin) in self.called_variants(&function, edge, &around) {
            let Some(evaluation) = &mut self.evaluation else {
                break;
            };
            let key = evaluation.add_variant(&edge.function_hash, variant);
            let known = self.with_values_in(edge, &key, object).into_iter();
            for edge in known.filter(|edge| !is_open(edge, self.file)) {
                let edge = sent_from(edge, &origin);
                if !called.contains(&edge) {
                    called.push(edge);
                }
            }
        }
        // The name of a parameter is no destination if a caller tells its value.
        if !called.is_empty() {
            edges.retain(|edge| !is_open(edge, self.file) && !called.contains(edge));
        }
        edges.extend(called);
        edges
    }

    /// `function_hash`: names the function, or a variant of it.
    fn with_values_in(
        &mut self,
        edge: &Sited<MessageEdge>,
        function_hash: &str,
        object: &Object,
    ) -> Vec<MessageEdge> {
        let calls = self.bound_calls(edge);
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
                with_local_values(edge, function, self.file, evaluation, &calls, is_value)
            }
            None => vec![edge.item.clone()],
        }
    }

    /// Can the value of `parameter` reach a destination of `edge`?
    fn is_origin(&self, parameter: &str, edge: &MessageEdge) -> bool {
        is_read(parameter, edge) || is_source(parameter, edge, self.file)
    }

    /// The fields of `edge` that call a helper, by their text.
    fn bound_calls(&mut self, edge: &MessageEdge) -> Vec<(String, Expr)> {
        let Some(evaluation) = &mut self.evaluation else {
            return vec![];
        };
        let function = (edge.function_name.as_str(), edge.function_hash.as_str());
        let mut calls = Vec::new();
        for source in fields_of(edge).filter(|source| is_call(source)) {
            let files = &self.files.project_ir.files;
            let bound = evaluation
                .evaluator
                .bound_call(source, function, self.file, files);
            if let Some((call, helpers)) = bound {
                evaluation.add_helpers(helpers);
                calls.push((source.to_string(), call));
            }
        }
        calls
    }

    /// `function` once for each call of it, with the passed values as defaults, and an edge of
    /// the function that names them.
    fn called_variants(
        &self,
        function: &ParsedCallable,
        edge: &MessageEdge,
        around: &[FunctionId],
    ) -> Vec<(ParsedCallable, MessageEdge)> {
        let (language, project_ir) = (self.file.language, self.files.project_ir);
        let rules = rules(language);
        let mut callers: HashMap<&str, MessageFile> = HashMap::new();
        let mut variants = Vec::new();
        for (file, call) in calls_of(&function.metadata, language, project_ir) {
            let Some(passed) = rules.passed_arguments(&function.metadata, &call.metadata) else {
                continue;
            };
            let caller = callers.entry(file.file_path.as_str());
            let caller = caller.or_insert_with(|| self.files.open_with(file, true));
            variants.extend(caller.variants_of(function, edge, (call, &passed), around));
        }
        variants
    }

    /// `function` with the values that `passed`, the arguments of a call in this file, can have.
    fn variants_of(
        &mut self,
        function: &ParsedCallable,
        edge: &MessageEdge,
        (call, passed): (&ParsedCallStatement, &[(String, String)]),
        around: &[FunctionId],
    ) -> Vec<(ParsedCallable, MessageEdge)> {
        // Exchange and routing key belong together. Not the payload.
        let is_field = |name: &str| fields_of(edge).any(|field| field == name);
        let fields: Vec<_> = DestinationField::ALL
            .into_iter()
            .filter_map(|field| {
                let (_, source) = passed.iter().find(|(p, _)| edge.field(field) == Some(p))?;
                Some((field, source.clone()))
            })
            .collect();
        let matters = |name: &str| {
            let mut parameters = function.metadata.parameters.iter();
            parameters.any(|p| p.name == name && text_default(p).is_some())
                || self.is_origin(name, edge)
        };
        let others: Vec<_> = passed
            .iter()
            .filter(|(p, _)| !is_field(p) && matters(p))
            .collect();
        let others: Vec<_> = others
            .into_iter()
            .map(|(parameter, source)| {
                let fields = [(DestinationField::Topic, source.clone())];
                let found = self.argument_values(&fields, call, edge, around);
                let values: Vec<_> = found.into_iter().filter_map(|edge| edge.topic).collect();
                (parameter, values)
            })
            .collect();
        let mut variants = Vec::new();
        for values in self.argument_values(&fields, call, edge, around) {
            let mut called = vec![function.clone()];
            for (field, _) in &fields {
                let parameter = edge.field(*field).unwrap_or_default();
                let value = values.field(*field).map(str::to_string);
                called = with_argument(called, parameter, value.as_slice());
            }
            for (parameter, values) in &others {
                called = with_argument(called, parameter, values);
            }
            variants.extend(called.into_iter().map(|variant| (variant, values.clone())));
        }
        variants
    }

    /// The known values that `fields`, arguments of `call` in this file, have together: an edge
    /// for each. None if one of them is an expression that is no name, lookup or call: the
    /// resolver would take a part of it for the whole.
    fn argument_values(
        &mut self,
        fields: &[(DestinationField, String)],
        call: &ParsedCallStatement,
        edge: &MessageEdge,
        around: &[FunctionId],
    ) -> Vec<MessageEdge> {
        let resolver = self.files.resolver;
        let is_constant = |source: &str| resolver.values.eval_own(source, self.file).is_some();
        let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
        let is_readable = |source: &str| {
            unquote(source).is_some()
                || source.chars().all(in_name)
                || is_call(source)
                || env_lookup_in(source, self.file).is_some()
                || is_constant(source)
        };
        if !fields.iter().all(|(_, source)| is_readable(source)) {
            return vec![];
        }
        let passed = MessageEdge {
            file_path: self.file.file_path.clone(),
            ..edge.clone()
        };
        let passed = Sited::at(call, with_fields(passed, fields, &call.metadata));
        let edges = self.with_object(&passed, &Object::new(), around);
        // A name that the caller binds has no known value if it is still there.
        let is_known = |source: &str| {
            let root = source.split('.').next().unwrap_or(source);
            source.is_empty()
                || unquote(source).is_some()
                || env_lookup_in(source, self.file).is_some()
                || bindings_at(root, &call.metadata, self.file) == 0
                    && (declares(root, self.file)
                        || resolver.values.eval_own(source, self.file).is_some())
        };
        edges
            .into_iter()
            .filter(|edge| fields_of(edge).all(is_known))
            .map(|edge| resolve_fields(&edge, self.file, &self.env, resolver))
            .filter(|edge| edge.unresolved.is_empty())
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
