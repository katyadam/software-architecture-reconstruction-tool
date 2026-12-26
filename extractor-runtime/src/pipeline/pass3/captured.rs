//! The functions around a nested one: their variables hide those of the module.

use models::{ParsedCallable, ir::ast::NestedRef};

/// Deepest nesting that is followed.
const MAX_DEPTH: usize = 8;

/// The function around the function `hash`, and what it knows of that.
pub(super) fn function_around<'c>(
    hash: &str,
    callables: &'c [ParsedCallable],
) -> Option<(&'c ParsedCallable, &'c NestedRef)> {
    callables.iter().find_map(|outer| {
        let mut nested = outer.ast.nested.iter();
        Some((outer, nested.find(|n| n.hash == hash)?))
    })
}

/// `function_around` the function `hash`, that around the result, and so on.
pub(super) fn functions_around<'c>(
    hash: &str,
    callables: &'c [ParsedCallable],
) -> impl Iterator<Item = (&'c ParsedCallable, &'c NestedRef)> {
    let next =
        |(outer, _): &(&'c ParsedCallable, _)| function_around(&outer.metadata.hash, callables);
    std::iter::successors(function_around(hash, callables), next).take(MAX_DEPTH)
}

/// Is `name` in the function `hash` a variable of a function around it?
pub(super) fn is_captured(name: &str, hash: &str, callables: &[ParsedCallable]) -> bool {
    let mut around = functions_around(hash, callables);
    around.any(|(_, nested)| nested.captured.iter().any(|captured| captured == name))
}
