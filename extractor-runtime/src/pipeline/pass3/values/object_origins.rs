//! Whether an object gives all values that a result needs.

use models::{
    interaction_kind::host_of,
    ir::origins::{Files, Origin},
};
use statix::objects::{MadeObject, Object};

/// The origins of `found`, what `evaluate` gives for `object`, one of `objects`. They are not known
/// if it changes with a value that only another object has.
pub(crate) fn origins_of<T: PartialEq>(
    found: &T,
    (object, files): &MadeObject,
    objects: &[MadeObject],
    mut evaluate: impl FnMut(&Object) -> T,
) -> Vec<Origin> {
    let filled = with_values_of(object, objects);
    let is_known = filled == *object || evaluate(&filled) == *found;
    let origin = |files: &Files| Origin {
        files: files.clone(),
        is_known,
        is_given: false,
    };
    files.iter().map(origin).collect()
}

/// `object` with the values that `others` have for the names it has no known one for.
fn with_values_of(object: &Object, others: &[MadeObject]) -> Object {
    let is_known = |object: &Object, name: &str| {
        let values = object.get(name);
        values.is_some_and(|values| !values.iter().any(|value| is_open(value)))
    };
    let mut filled = object.clone();
    for (other, _) in others {
        for (name, values) in other {
            if !is_known(&filled, name) && is_known(other, name) {
                filled.insert(name.clone(), values.clone());
            }
        }
    }
    // Without a known one, any value shows whether the name matters.
    for (name, values) in others.iter().flat_map(|(other, _)| other) {
        let value = filled.entry(name.clone());
        value.or_insert_with(|| values.clone());
    }
    filled
}

/// Has `text` a hole that can decide where a request goes? Not after a known host.
fn is_open(text: &str) -> bool {
    match text.contains("://") {
        true => host_of(text).contains('{'),
        false => text.contains('{'),
    }
}
