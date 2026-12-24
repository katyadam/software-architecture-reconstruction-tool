//! Message edges in a loop over a list: fields of one item stay together.

use std::collections::HashMap;

use models::{MessageEdge, ParsedCallable};

use super::{
    FileSnapshot,
    resolution::{MAX_RESOLUTION_DEPTH, resolve_edge_fields, visible_aliases},
    values::composite_items,
};

/// `resolve_edge_fields`, once per item of the list that `edge` loops over, if any.
pub(super) fn resolve_by_item(
    edge: &MessageEdge,
    callable: &ParsedCallable,
    bindings: &HashMap<&str, &str>,
    file_path: &str,
    files: &[FileSnapshot],
    known_values: &HashMap<String, Vec<String>>,
) -> Vec<MessageEdge> {
    let resolve = |bindings: &HashMap<&str, &str>| {
        resolve_edge_fields(edge, callable, bindings, file_path, files, known_values)
    };
    let aliases = visible_aliases(callable, files);
    let Some((variable, items)) = list_variable(edge, bindings, &aliases) else {
        return resolve(bindings);
    };
    let of_item = |item: String| {
        let list = format!("[]{{{item}}}");
        let mut bindings = bindings.clone();
        bindings.insert(variable, &list);
        resolve(&bindings)
    };
    items.into_iter().flat_map(of_item).collect()
}

/// The variable that at least two of exchange, routing key and queue are fields of, and the items
/// of the list it stands for: `b.Queue` and `b.Key` in `for _, b := range bindings`.
fn list_variable<'a>(
    edge: &'a MessageEdge,
    bindings: &HashMap<&str, &str>,
    aliases: &HashMap<String, String>,
) -> Option<(&'a str, Vec<String>)> {
    let fields = [&edge.exchange, &edge.routing_key, &edge.queue];
    let mut variables: Vec<&str> = fields
        .into_iter()
        .filter_map(|field| Some(field.as_deref()?.split_once('.')?.0))
        .collect();
    variables.sort_unstable();
    let variable = variables.windows(2).find(|pair| pair[0] == pair[1])?[0];
    let mut list = variable;
    for _ in 0..MAX_RESOLUTION_DEPTH {
        let Some(bound) = bindings.get(list).copied() else {
            let Some(alias) = aliases.get(list) else {
                break;
            };
            list = alias;
            continue;
        };
        list = bound;
    }
    let items = composite_items(list);
    (list.starts_with('[') && items.len() > 1).then_some((variable, items))
}
