//! The values of `@property`: a read of the attribute runs a method.

use std::collections::BTreeSet;

use models::{
    ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{objects::Env, or_value::PASSED, symbolic::is_none};

use super::{
    helpers::simple_name,
    maker_arguments::is_open,
    names::{Class, Names},
    object_arguments::bind,
    object_values::{
        INIT, POST_INIT, Values, closed, definitions, either, field, fields_set, typed,
    },
    returned_objects::returns,
    scope::Scope,
};

type Property<'a> = (&'a TypedFileRecord, &'a ParsedCallable);

impl<'a> Names<'a> {
    /// The properties of an object of `class`, as attributes, with what they run.
    fn properties(&self, class: Class<'a>) -> Vec<(String, Property<'a>)> {
        let lineage = self.lineage(class).into_iter();
        let names =
            lineage.flat_map(|(f, class)| f.declared_types.classes[class].properties.keys());
        let names: BTreeSet<_> = names.collect();
        let properties = names.into_iter();
        properties
            .filter_map(|name| Some((field(name), self.property_of(class, name)?)))
            .collect()
    }
}

impl<'a> Values<'a, '_> {
    /// Adds those that need nothing of the constructor, which can read them.
    pub fn add_first_properties(&self, class: Class<'a>, attributes: &mut Env, left: usize) {
        if self.names.properties(class).is_empty() {
            return;
        }
        let mut found = attributes.clone();
        for (_, method) in definitions(&self.names.lineage(class)) {
            if [INIT, POST_INIT].contains(&simple_name(&method.metadata)) {
                let set = fields_set(&method.ast.statements).into_iter();
                found.extend(set.map(|name| (name, typed(Expr::Var(PASSED.to_string())))));
            }
        }
        self.add_properties(class, &mut found, left);
        found.retain(|name, (_, value)| !attributes.contains_key(name) && !is_open(value));
        attributes.extend(found);
    }

    /// Adds the properties of an object of `class` to its other `attributes`. `left`: see
    /// [`Values::object`].
    pub fn add_properties(&self, class: Class<'a>, attributes: &mut Env, left: usize) {
        let mut pending = self.names.properties(class);
        // Until it has its value, a property is unknown for the others.
        for (name, _) in &pending {
            bind(attributes, name, Expr::Var(PASSED.to_string()));
        }
        let mut before = usize::MAX;
        while pending.len() < before {
            before = pending.len();
            pending.retain(|(name, method)| {
                let value = self.property(class, *method, attributes, left);
                let is_unknown = is_open(&value);
                bind(attributes, name, value);
                is_unknown
            });
        }
    }

    /// What `method`, that of a property, returns for an object of `class`.
    fn property(
        &self,
        class: Class<'a>,
        (file, method): Property<'a>,
        attributes: &Env,
        left: usize,
    ) -> Expr {
        let Some(function) = self.evaluate.function(file, &method.metadata.hash) else {
            return Expr::Empty;
        };
        let mut known = self.objects_around(file, &function);
        known.extend(attributes.clone());
        known.extend(self.objects_in(file, function.clone(), &known, left));
        let scope = Scope {
            class: Some(class),
            ..Scope::inside(file, &method.metadata.hash)
        };
        let returned = returns(&function.ast.statements).into_iter();
        let values = returned.map(|(value, at)| {
            let offset = at.saturating_sub(function.ast.start);
            let names = (self.evaluate).names_at(file, &function, Some(offset), &known);
            let object = self.object_in(&scope, value, &names, left);
            object.unwrap_or_else(|| closed(self.evaluate.value(file, value, &names)))
        });
        // An early `return None` hides no other value.
        let values = values.filter(|value| !is_none(value));
        values.reduce(either).unwrap_or_default()
    }
}
