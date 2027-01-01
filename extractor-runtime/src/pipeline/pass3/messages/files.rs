//! The message edges of a file with the values that their variables can have.

use models::{
    DestinationField, MessageEdge, ParsedCallable,
    ir::{
        origins::{Files, Found, Origin, add},
        project::{ProjectIR, Sited, TypedFileRecord},
    },
};
use statix::{
    expr::text_default,
    objects::{MadeObject, Object},
};
use std::collections::HashMap;

use crate::pipeline::pass3::{
    callables::FileEvaluation,
    callers::{
        call_sites::CallsOf,
        wrappers::{FunctionId, inside},
    },
    captured::functions_around,
    environment::file_env::Env,
    messages::{
        destination_fields::{fields_of, is_read, is_source, sent_from},
        edges::{Resolver, env_lookup_in, resolve_fields},
        expressions::{is_composed, to_default_exchange},
        local_values::{
            Bound, has_locals, is_call, reads_locals, reads_objects, with_local_values,
        },
        open_keys::{has_made_key, has_open_part, is_made_key, mark_known_part},
    },
    values::{evaluations::Evaluations, object_origins::origins_of},
};

/// What the evaluation of the edges of any file needs.
pub(super) struct MessageFiles<'e, 'a> {
    pub project_ir: &'a ProjectIR,
    pub resolver: &'e Resolver<'a>,
    pub env_of: &'a dyn Fn(&TypedFileRecord) -> Env,
    pub evaluations: &'e Evaluations<'a>,
    pub calls_of: &'e CallsOf<'a>,
}

/// An edge with the values that callers pass, and the files that make the objects they come from.
pub(super) type Sent = (MessageEdge, Files);

/// One file with the values of its names.
pub(super) struct MessageFile<'e, 'a> {
    pub(super) files: &'e MessageFiles<'e, 'a>,
    pub(super) file: &'a TypedFileRecord,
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
        let objects =
            self.evaluations
                .objects_of(file, &functions.collect::<Vec<_>>(), false, false);
        let mut edges = file.raw_message_edges.iter();
        let reads = |edge: &Sited<MessageEdge>| {
            let objects = objects.get(&edge.function_hash);
            objects.is_some_and(|objects| reads_objects(edge, objects))
        };
        let evaluates = reads_locals(file)
            || edges.any(|e| reads(e) || has_made_key(e) || self.reads_expressions(e, file));
        MessageFile {
            objects,
            ..self.open_with(file, evaluates)
        }
    }

    pub(super) fn open_with(
        &'e self,
        file: &'a TypedFileRecord,
        evaluates: bool,
    ) -> MessageFile<'e, 'a> {
        let opened = evaluates.then(|| self.evaluations.open(file)).flatten();
        let evaluation = opened.map(|opened| FileEvaluation::clone(&opened));
        let env = evaluation.as_ref().map(|evaluation| evaluation.env.clone());
        let env = env.unwrap_or_else(|| (self.env_of)(file));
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
            let (of, evaluations) = ((self.file, &edge.function_hash[..]), self.files.evaluations);
            let addresses = |object: &Object| {
                let edges = self.with_object(edge, object, &[]).into_iter();
                edges.map(|(edge, _)| address_of(&edge)).collect()
            };
            let given = evaluations.given(of, made, addresses);
            for (edge, passed) in found {
                let is_given = given.contains(&address_of(&edge));
                let origins = origins.iter().map(|origin| Origin {
                    files: &origin.files | &passed,
                    is_known: origin.is_known,
                    is_given,
                });
                add(&mut edges, edge, origins.collect());
            }
        }
        // The default of a parameter is a possible value, also if each object got another one.
        if reads_objects(edge, &objects) {
            let defaults = self.with_object(edge, &Object::new(), &[]).into_iter();
            let defaults = defaults.map(|(edge, _)| edge);
            let is_open = |e: &_| has_locals(e, self.file) || reads_objects(e, &objects);
            for edge in defaults
                .filter(|e| !is_open(e))
                .chain(self.setting_like(edge))
            {
                let origin = Origin {
                    files: Files::new(),
                    is_known: true,
                    is_given: false,
                };
                add(&mut edges, edge, vec![origin]);
            }
        }
        let mut source = edge.item.clone();
        self.files.close(&mut source, (self.file, &self.env));
        for (found, _) in &mut edges {
            mark_known_part(found, &source.routing_key);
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
    pub(super) fn with_object(
        &mut self,
        edge: &Sited<MessageEdge>,
        object: &Object,
        around: &[FunctionId],
    ) -> Vec<Sent> {
        let edges = self.with_values_in(edge, None, object).into_iter();
        let edges = edges.map(|edge| (edge, Files::new())).collect();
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
        mut edges: Vec<Sent>,
        (edge, hash): (&Sited<MessageEdge>, &str),
        object: &Object,
        around: &[FunctionId],
    ) -> Vec<Sent> {
        // With its helper calls bound.
        let evaluation = self.evaluation.as_ref();
        let Some(function) = evaluation.and_then(|e| e.function(hash)) else {
            return edges;
        };
        let parameters = &function.metadata.parameters;
        let is_changed = edges != [(edge.item.clone(), Files::new())];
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
        for (variant, (origin, files)) in self.called_variants(&function, edge, object, &around) {
            let known = self
                .with_values_in(edge, Some(&variant), object)
                .into_iter();
            for edge in known.filter(|edge| !is_open(edge, self.file)) {
                let edge = (sent_from(edge, &origin), files.clone());
                if !called.contains(&edge) {
                    called.push(edge);
                }
            }
        }
        // The name of a parameter is no destination if a caller tells its value.
        if !called.is_empty() {
            edges.retain(|sent| {
                // Nor is what it is a part of, on the same exchange.
                let tells = |called: &Sent| called.0.exchange == sent.0.exchange;
                let is_told = has_open_part(&sent.0) && called.iter().any(tells);
                !is_told && !is_open(&sent.0, self.file) && !called.contains(sent)
            });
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
    pub(super) fn is_origin(&self, parameter: &str, edge: &MessageEdge) -> bool {
        is_read(parameter, edge, self.file) || is_source(parameter, edge, self.file)
    }

    /// The expressions in the fields of `edge`, and the constants that they name.
    fn bound(&mut self, edge: &MessageEdge) -> Bound {
        let Some(evaluation) = &mut self.evaluation else {
            return Bound::default();
        };
        let (files, own) = (self.files, self.file);
        let function = (edge.function_name.as_str(), edge.function_hash.as_str());
        let is_expression =
            |raw: &&str| is_call(raw) || is_composed(raw, edge, own) || is_made_key(raw, edge);
        let sources = fields_of(edge).filter(is_expression);
        let expressions = sources.filter_map(|raw| {
            let bound = files.bind(raw, function, own, evaluation);
            let is_made = bound.is_none() && is_made_key(raw, edge);
            let parsed = is_made.then(|| evaluation.evaluator.parsed(raw));
            Some((raw.to_string(), bound.or(parsed.flatten())?))
        });
        let expressions = expressions.collect();
        let constants = files.constants(edge, (own, &self.env), evaluation);
        Bound {
            expressions,
            constants,
        }
    }
}

/// Where `edge` leads: its exchange if it has a name, else all its fields.
fn address_of(edge: &MessageEdge) -> Vec<String> {
    let is_named = |name: &String| !name.trim_matches(['"', '\'']).is_empty();
    let fields = DestinationField::ALL.iter().filter_map(|f| edge.field(*f));
    let fields = || fields.map(str::to_string).collect();
    let exchange = edge.exchange.clone().filter(is_named);
    exchange.map_or_else(fields, |name| vec![name])
}
