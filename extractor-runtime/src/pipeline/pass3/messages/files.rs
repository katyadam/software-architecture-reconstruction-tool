//! The message edges of a file with the values that their variables can have.

use models::{
    DestinationField, MessageEdge, ParsedCallStatement, ParsedCallable,
    ir::{
        origins::{Files, Found, Origin, add},
        project::{ProjectIR, Sited, TypedFileRecord},
    },
};
use statix::{
    callables::IndexedCallables,
    expr::text_default,
    objects::{MadeObject, Object},
    strings::unquote,
};
use std::collections::HashMap;

use crate::{
    language_rules::rules,
    pipeline::pass3::{
        callables::FileEvaluation,
        callers::{
            call_sites::CallsOf,
            shadowing::bindings_at,
            wrappers::{FunctionId, inside, with_argument},
        },
        captured::functions_around,
        environment::{file_env::Env, settings_parameters::settings_parameters},
        messages::{
            destination_fields::{fields_of, is_read, is_source, sent_from, with_fields},
            edges::{Resolver, env_lookup_in, resolve_fields},
            expressions::{is_bound_once, is_composed, to_default_exchange},
            local_values::{
                Bound, has_locals, is_call, reads_locals, reads_objects, with_local_values,
            },
        },
        values::{definitions::declares, evaluations::Evaluations, object_origins::origins_of},
    },
};

/// What the evaluation of the edges of any file needs.
pub(super) struct MessageFiles<'e, 'a> {
    pub project_ir: &'a ProjectIR,
    pub resolver: &'e Resolver<'a>,
    pub callables: &'a IndexedCallables<'a>,
    pub env_of: &'a dyn Fn(&TypedFileRecord) -> Env,
    pub evaluations: &'e Evaluations<'a>,
    pub calls_of: &'e CallsOf<'a>,
}

/// One file with the values of its names.
pub(super) struct MessageFile<'e, 'a> {
    files: &'e MessageFiles<'e, 'a>,
    file: &'a TypedFileRecord,
    pub env: Env,
    evaluation: Option<FileEvaluation<'a>>,
    /// What each function of an edge sees of the objects that it can run on.
    objects: HashMap<String, Vec<MadeObject>>,
}

impl<'e, 'a> MessageFiles<'e, 'a> {
    pub fn open(&'e self, file: &'a TypedFileRecord) -> MessageFile<'e, 'a> {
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
        let evaluates =
            reads_locals(file) || edges.any(|e| reads(e) || self.reads_expressions(e, file));
        MessageFile {
            objects,
            ..self.open_with(file, evaluates)
        }
    }

    fn open_with(&'e self, file: &'a TypedFileRecord, evaluates: bool) -> MessageFile<'e, 'a> {
        let env = (self.env_of)(file);
        let evaluation = evaluates
            .then(|| {
                let files = &self.project_ir.files;
                let env = (env.clone(), self.evaluations.given);
                FileEvaluation::new(file, self.callables, env, true, files)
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

impl MessageFile<'_, '_> {
    /// `edge` once for each combination of values that its names can have, for each object that its
    /// function can run on. With the files that make the object.
    pub fn with_values(&mut self, edge: &Sited<MessageEdge>) -> Found<MessageEdge> {
        let objects = self.objects.get(&edge.function_hash).cloned();
        let objects = objects.unwrap_or_else(|| vec![(Object::new(), vec![Files::new()])]);
        let mut edges = Vec::new();
        for made in &objects {
            let found = self.with_object(edge, &made.0, &[]);
            let evaluate = |object: &Object| self.with_object(edge, object, &[]);
            let origins = origins_of(&found, made, &objects, evaluate);
            for edge in found {
                add(&mut edges, edge, origins.clone());
            }
        }
        // The default of a parameter is a possible value, also if each object got another one.
        if reads_objects(edge, &objects) {
            let defaults = self.with_object(edge, &Object::new(), &[]).into_iter();
            let is_open = |e: &_| has_locals(e, self.file) || reads_objects(e, &objects);
            for edge in defaults
                .filter(|e| !is_open(e))
                .chain(self.setting_like(edge))
            {
                let origin = Origin {
                    files: Files::new(),
                    is_known: true,
                };
                add(&mut edges, edge, vec![origin]);
            }
        }
        for (found, _) in &mut edges {
            self.files.close(found, (self.file, &self.env));
            to_default_exchange(found, edge, self.file);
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

    /// With the defaults of the parameters, and with the arguments of each call of the function and
    /// of those around it. `around`: the functions whose calls are followed already.
    fn with_object(
        &mut self,
        edge: &Sited<MessageEdge>,
        object: &Object,
        around: &[FunctionId],
    ) -> Vec<MessageEdge> {
        let edges = self.with_values_in(edge, None, object);
        let outer = functions_around(&edge.function_hash, &self.file.callables);
        let outer = outer.map(|(outer, _)| outer.metadata.hash.as_str());
        let functions = std::iter::once(edge.function_hash.as_str()).chain(outer);
        functions.fold(edges, |edges, function| {
            self.with_arguments(edges, (edge, function), object, around)
        })
    }

    /// `edges`, those of `edge` so far, with the arguments of each call of the function `hash`.
    fn with_arguments(
        &mut self,
        mut edges: Vec<MessageEdge>,
        (edge, hash): (&Sited<MessageEdge>, &str),
        object: &Object,
        around: &[FunctionId],
    ) -> Vec<MessageEdge> {
        // With its helper calls bound.
        let evaluation = self.evaluation.as_ref();
        let Some(function) = evaluation.and_then(|e| e.function(hash)) else {
            return edges;
        };
        let parameters = &function.metadata.parameters;
        let is_changed = edges != [edge.item.clone()];
        let is_wrapper = parameters
            .iter()
            .any(|p| self.is_origin(&p.name, edge) || is_changed && text_default(p).is_some());
        let around = inside(around, self.file, hash);
        let Some(around) = around.filter(|_| is_wrapper) else {
            return edges;
        };
        let is_open = |edge: &MessageEdge, file| {
            has_locals(edge, file) || parameters.iter().any(|p| is_read(&p.name, edge, self.file))
        };
        let mut called = Vec::new();
        for (variant, origin) in self.called_variants(&function, edge, &around) {
            let known = self
                .with_values_in(edge, Some(&variant), object)
                .into_iter();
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

    /// `variant`: the function, or one around it, with other defaults.
    fn with_values_in(
        &mut self,
        edge: &Sited<MessageEdge>,
        variant: Option<&ParsedCallable>,
        object: &Object,
    ) -> Vec<MessageEdge> {
        let bound = self.bound(edge);
        let is_value = |name: &str, text: &str| self.files.is_value(name, text, self.file);
        match &self.evaluation {
            Some(evaluation) => {
                let function = (variant, object);
                with_local_values(edge, function, self.file, evaluation, &bound, is_value)
            }
            None => vec![edge.item.clone()],
        }
    }

    /// Can the value of `parameter` reach a destination of `edge`?
    fn is_origin(&self, parameter: &str, edge: &MessageEdge) -> bool {
        is_read(parameter, edge, self.file) || is_source(parameter, edge, self.file)
    }

    /// The expressions in the fields of `edge`, and the constants that they name.
    fn bound(&mut self, edge: &MessageEdge) -> Bound {
        let Some(evaluation) = &mut self.evaluation else {
            return Bound::default();
        };
        let (files, own) = (self.files, self.file);
        let function = (edge.function_name.as_str(), edge.function_hash.as_str());
        let sources = fields_of(edge).filter(|raw| is_call(raw) || is_composed(raw, edge, own));
        let expressions = sources
            .filter_map(|raw| Some((raw.to_string(), files.bind(raw, function, own, evaluation)?)))
            .collect();
        let constants = files.constants(edge, (own, &self.env), evaluation);
        Bound {
            expressions,
            constants,
        }
    }

    /// `function` once for each call of it, with the passed values as defaults, and an edge of
    /// the function that names them.
    fn called_variants(
        &self,
        function: &ParsedCallable,
        edge: &MessageEdge,
        around: &[FunctionId],
    ) -> Vec<(ParsedCallable, MessageEdge)> {
        let language = self.file.language;
        let rules = rules(language);
        let mut callers: HashMap<&str, MessageFile> = HashMap::new();
        let mut variants = Vec::new();
        // Not the payload.
        let matters = |name: &str| {
            let mut parameters = function.metadata.parameters.iter();
            parameters.any(|p| p.name == name && text_default(p).is_some())
                || self.is_origin(name, edge)
        };
        for (file, call) in (self.files.calls_of)(&function.metadata, language) {
            let Some(mut passed) = rules.passed_arguments(&function.metadata, &call.metadata)
            else {
                continue;
            };
            passed.retain(|(parameter, _)| matters(parameter));
            let caller = callers.entry(file.file_path.as_str());
            let caller = caller.or_insert_with(|| self.files.open_with(file, true));
            variants.extend(caller.variants_of(function, edge, (call, &passed), around));
        }
        variants
    }

    /// `function` with the values that `passed`, the arguments of a call in this file, can have.
    /// Those of one call belong together, like exchange and routing key.
    fn variants_of(
        &mut self,
        function: &ParsedCallable,
        edge: &MessageEdge,
        (call, passed): (&ParsedCallStatement, &[(String, String)]),
        around: &[FunctionId],
    ) -> Vec<(ParsedCallable, MessageEdge)> {
        let is_field = |name: &str| fields_of(edge).any(|field| field == name);
        // Without the value of a field there is no edge; another one can be left out.
        let (fields, others): (Vec<_>, Vec<_>) = passed.iter().partition(|(p, _)| is_field(p));
        let known = others.into_iter().filter(|(_, source)| {
            let alone = [(DestinationField::Topic, source.clone())];
            !self.argument_values(&alone, call, edge, around).is_empty()
        });
        // One edge can carry as many values as it has fields.
        let slots: Vec<_> = DestinationField::ALL
            .into_iter()
            .zip(fields.into_iter().chain(known))
            .collect();
        let sources: Vec<_> = slots.iter().map(|(at, (_, s))| (*at, s.clone())).collect();
        let mut variants = Vec::new();
        for values in self.argument_values(&sources, call, edge, around) {
            let mut called = function.clone();
            for (parameter, _) in passed {
                called = with_argument(called, parameter, None);
            }
            for (slot, (parameter, _)) in &slots {
                called = with_argument(called, parameter, values.field(*slot));
            }
            variants.push((called, values));
        }
        variants
    }

    /// Is `source` a known field of `root`, a parameter with settings?
    fn is_setting(&self, source: &str, root: &str) -> bool {
        let project_ir = self.files.project_ir;
        let file_at = |path: &str| project_ir.files.iter().find(|f| f.file_path == path);
        self.env.contains_key(source)
            && settings_parameters(self.file, project_ir, &file_at).contains_key(root)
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
        let passed = MessageEdge {
            file_path: self.file.file_path.clone(),
            ..edge.clone()
        };
        let passed = Sited::at(call, with_fields(passed, fields, &call.metadata));
        let is_constant = |source: &str| resolver.values.eval_own(source, self.file).is_some();
        let in_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
        let is_readable = |source: &str| {
            unquote(source).is_some()
                || source.chars().all(in_name)
                || is_call(source)
                || is_composed(source, &passed, self.file)
                || env_lookup_in(source, self.file).is_some()
                || is_constant(source)
        };
        if !fields.iter().all(|(_, source)| is_readable(source)) {
            return vec![];
        }
        let edges = self.with_object(&passed, &Object::new(), around);
        // A name that the caller binds has no known value if it is still there.
        let is_known = |source: &str| {
            let root = source.split('.').next().unwrap_or(source);
            source.is_empty()
                || unquote(source).is_some()
                || env_lookup_in(source, self.file).is_some()
                || bindings_at(root, &call.metadata, self.file) == 0
                    && (declares(root, self.file)
                        || is_bound_once(source, self.file)
                        || resolver.values.eval_own(source, self.file).is_some())
                || self.is_setting(source, root)
        };
        edges
            .into_iter()
            .filter(|edge| fields_of(edge).all(is_known))
            .map(|edge| resolve_fields(&edge, self.file, &self.env, resolver))
            .filter(|edge| edge.unresolved.is_empty())
            .collect()
    }
}
