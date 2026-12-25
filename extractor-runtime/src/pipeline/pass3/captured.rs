//! The variables of the functions around a nested one, which hide those of the module.

use models::ParsedCallable;

/// Deepest nesting that is followed.
const MAX_DEPTH: usize = 8;

/// The variables that the functions around the function `hash` bind, the innermost first, each
/// with the hash of the function whose captured scope has its value.
pub(super) fn captured_names<'c>(
    hash: &'c str,
    callables: &'c [ParsedCallable],
) -> impl Iterator<Item = (&'c str, &'c str)> {
    let around = move |hash: &str| {
        callables.iter().find_map(|outer| {
            let mut nested = outer.ast.nested.iter();
            Some((outer, nested.find(|n| n.hash == hash)?))
        })
    };
    let levels =
        std::iter::successors(around(hash), move |(outer, _)| around(&outer.metadata.hash));
    levels.take(MAX_DEPTH).flat_map(|(_, nested)| {
        let names = nested.captured.iter();
        names.map(|name| (name.as_str(), nested.hash.as_str()))
    })
}

/// Is `name` in the function `hash` a variable of a function around it?
pub(super) fn is_captured(name: &str, hash: &str, callables: &[ParsedCallable]) -> bool {
    captured_names(hash, callables).any(|(captured, _)| captured == name)
}
