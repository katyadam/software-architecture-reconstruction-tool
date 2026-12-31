//! The objects that `new` makes, and the values that their constructors give the fields.

mod arguments;
pub mod client_beans;
mod constructors;
mod index;
mod named;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use models::{
    ir::{
        origins::{Files, add},
        project::TypedFileRecord,
    },
    placeholders::without_secrets,
};
use statix::objects::{Evaluate, FindObjects, MadeObject, Object};

use crate::extraction::{
    calls::targets::Method, endpoints::spring_data_rest::module::root, spring_values::is_usable,
};

pub(super) use arguments::initializer;
pub use index::Objects;

/// The declaring file of a type and its path there.
type Class<'a> = (&'a TypedFileRecord, &'a str);

/// Known texts by the name that they have in a method.
type Names = BTreeMap<String, String>;

/// How many objects and factory methods are followed that make or call each other.
const MAX_MAKERS: usize = 3;

impl<'a> FindObjects<'a> for Objects<'a> {
    fn objects_of(
        &self,
        file: &'a TypedFileRecord,
        functions: &[&str],
        _with_arguments: bool,
        is_blank: bool,
        evaluate: &dyn Evaluate,
    ) -> HashMap<String, Vec<MadeObject>> {
        let finder = Finder {
            objects: self,
            evaluate,
            is_blank,
        };
        let functions: BTreeSet<_> = functions.iter().collect();
        let objects = functions.into_iter().filter_map(|hash| {
            let method = index::method_in(file, hash)?;
            Some((hash.to_string(), finder.seen_by((file, method))?))
        });
        objects.collect()
    }
}

struct Finder<'a, 'e> {
    objects: &'e Objects<'a>,
    evaluate: &'e dyn Evaluate,
    /// See [`FindObjects::objects_of`].
    is_blank: bool,
}

impl<'a> Finder<'a, '_> {
    /// What `method` sees of each object that it can run on. `None` if nothing is known of any.
    fn seen_by(&self, method: Method<'a>) -> Option<Vec<MadeObject>> {
        let class = index::class_around(method)?;
        let mut found: Vec<MadeObject> = Vec::new();
        for (of, made, origins) in self.objects_for(method, class, MAX_MAKERS).iter() {
            if !self.objects.runs(*of, class, method.1) {
                continue;
            }
            let mut names = self.names_in(method, class, made);
            names.extend(self.named(method, class, made, &names));
            // As shared code calls the fields of the object itself.
            let fields = self.fields_seen(class, made, false).into_iter();
            names.extend(fields.map(|(field, text)| (format!("self.{field}"), text)));
            names.retain(|name, text| {
                *text = without_secrets(text);
                let field = name.rsplit('.').next().unwrap_or(name);
                is_usable(field, text, &method.0.file_path)
            });
            let names = names.into_iter();
            let object = names.map(|(name, text)| (name, vec![text]));
            add(&mut found, object.collect(), origins.clone());
        }
        drop_unknown(&mut found);
        let is_any_known = found.iter().any(|(object, _)| !object.is_empty());
        is_any_known.then_some(found)
    }
}

/// Drops the objects of which nothing is known if the same module makes a known one, like a URL
/// with an unknown host beside one with a known host.
fn drop_unknown(found: &mut Vec<MadeObject>) {
    let modules = |files: &Files| {
        files
            .iter()
            .map(|path| root(path).to_string())
            .collect::<BTreeSet<_>>()
    };
    let is_known = |object: &Object| !object.is_empty();
    let known = found.iter().filter(|(object, _)| is_known(object));
    let known: Vec<_> = known.flat_map(|(_, files)| files).map(modules).collect();
    for (object, origins) in found.iter_mut() {
        origins.retain(|files| is_known(object) || !known.contains(&modules(files)));
    }
    found.retain(|(_, origins)| !origins.is_empty());
}
