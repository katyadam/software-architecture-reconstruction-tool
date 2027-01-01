//! The values that the callers of a function pass for the destinations of its messages.

use std::collections::HashMap;

use models::{
    DestinationField, MessageEdge, ParsedCallStatement, ParsedCallable, ir::project::Sited,
};
use statix::{expr::text_default, objects::Object, strings::unquote, symbolic::is_own_field};

use crate::{
    language_rules::rules,
    pipeline::pass3::{
        callers::{
            passed_objects::{can_run_on, hash_around, is_on_result},
            shadowing::bindings_at,
            wrappers::{FunctionId, with_argument},
        },
        environment::settings_parameters::settings_parameters,
        messages::{
            destination_fields::{fields_of, with_fields},
            edges::{env_lookup_in, resolve_fields},
            expressions::{is_bound_once, is_composed},
            files::{MessageFile, Sent},
            local_values::is_call,
            open_keys::{has_open_part, is_made_key},
        },
        values::definitions::declares,
    },
};

impl MessageFile<'_, '_> {
    /// `function` once for each call of it, with the passed values as defaults, and an edge of
    /// the function that names them. `object`: the one that the function runs on.
    pub(super) fn called_variants(
        &self,
        function: &ParsedCallable,
        edge: &MessageEdge,
        object: &Object,
        around: &[FunctionId],
    ) -> Vec<(ParsedCallable, Sent)> {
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
            if object.keys().any(|name| is_own_field(name)) {
                let own = hash_around(file, call);
                let evaluations = self.files.evaluations;
                let seen = evaluations.seen_by(file, own, is_on_result(call));
                if !can_run_on((file, call), function, &seen, object) {
                    continue;
                }
            }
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
    ) -> Vec<(ParsedCallable, Sent)> {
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
        for (values, files) in self.argument_values(&sources, call, edge, around) {
            let mut called = function.clone();
            for (parameter, _) in passed {
                called = with_argument(called, parameter, None);
            }
            for (slot, (parameter, _)) in &slots {
                called = with_argument(called, parameter, values.field(*slot));
            }
            variants.push((called, (values, files)));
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
    ) -> Vec<Sent> {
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
                || is_made_key(source, &passed)
                || is_composed(source, &passed, self.file)
                || env_lookup_in(source, self.file).is_some()
                || is_constant(source)
        };
        if !fields.iter().all(|(_, source)| is_readable(source)) {
            return vec![];
        }
        let alone = self.with_object(&passed, &Object::new(), around);
        let alone = self.known_among(alone, call);
        // An object can tell the rest.
        let is_open = alone.iter().any(|(edge, _)| has_open_part(edge));
        if !alone.is_empty() && !is_open {
            return alone;
        }
        let evaluations = self.files.evaluations;
        let seen = evaluations.seen_by(self.file, &passed.function_hash, false);
        let mut found = Vec::new();
        for (object, made_by) in seen.iter().filter(|(object, _)| !object.is_empty()) {
            let edges = self.with_object(&passed, object, around);
            for (edge, files) in self.known_among(edges, call) {
                let made_by = made_by.iter().map(|made| &files | made);
                found.extend(made_by.map(|files| (edge.clone(), files)));
            }
        }
        if found.is_empty() { alone } else { found }
    }

    /// Those of `edges`, made of arguments of `call`, whose values are all known, resolved.
    fn known_among(&self, edges: Vec<Sent>, call: &ParsedCallStatement) -> Vec<Sent> {
        let resolver = self.files.resolver;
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
        let known = edges
            .into_iter()
            .filter(|(edge, _)| fields_of(edge).all(is_known));
        known
            .map(|(edge, files)| {
                let edge = resolve_fields(&edge, self.file, &self.env, resolver);
                (edge, files)
            })
            .filter(|(edge, _)| edge.unresolved.is_empty())
            .collect()
    }
}
