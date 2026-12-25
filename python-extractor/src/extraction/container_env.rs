//! Environment variables a Python file reads, and those it sets for containers it
//! launches: `"env": [{"name": "TOPIC", "value": settings.TOPIC}, ..]`.

use statix::env_lookup::EnvUse;
use statix::python::{env_lookup::env_lookup, ts_language};
use statix::strings::unquote;
use tree_sitter::{Node, Parser};

use super::env_readers::with_plain_lookups;

pub fn env_use(code: &str) -> EnvUse {
    let mut out = EnvUse::default();
    if !["environ", "getenv", "\"env\"", "'env'"]
        .iter()
        .any(|hint| code.contains(hint))
    {
        return out;
    }
    let mut parser = Parser::new();
    let mut tree = match parser.set_language(&ts_language()) {
        Ok(()) => parser.parse(code, None),
        Err(_) => None,
    };
    let plain = (tree.as_ref()).and_then(|tree| with_plain_lookups(code, tree.root_node()));
    if let Some(plain) = &plain {
        tree = parser.parse(plain, None);
    }
    let code = plain.as_deref().unwrap_or(code);
    let mut open: Vec<Node> = tree.iter().map(|t| t.root_node()).collect();
    while let Some(node) = open.pop() {
        if let Some(lookup) = env_lookup(node, code) {
            out.reads.insert(lookup.name);
        }
        out.containers.extend(container(node, code));
        // Last child first, so that nodes come off in source order.
        let mut children: Vec<Node> = node.named_children(&mut node.walk()).collect();
        children.reverse();
        open.extend(children);
    }
    out
}

/// Variables of an `"env": [..]` pair. `None` for other nodes and lists without any.
fn container(node: Node, code: &str) -> Option<Vec<(String, String)>> {
    let entries = pair_value(node, "env", code).filter(|v| v.kind() == "list")?;
    let variables: Vec<_> = entries
        .named_children(&mut entries.walk())
        .filter_map(|entry| {
            let name = text(entry_value(entry, "name", code)?, code)?;
            let value = text(without_str(entry_value(entry, "value", code)?, code), code)?;
            Some((unquote(name)?.to_string(), value.to_string()))
        })
        .collect();
    (!variables.is_empty()).then_some(variables)
}

fn entry_value<'t>(entry: Node<'t>, key: &str, code: &str) -> Option<Node<'t>> {
    let pairs: Vec<Node> = entry.named_children(&mut entry.walk()).collect();
    pairs.iter().find_map(|p| pair_value(*p, key, code))
}

/// `str(x)` -> `x`: a variable's value is text anyway.
fn without_str<'t>(value: Node<'t>, code: &str) -> Node<'t> {
    let argument = value
        .child_by_field_name("function")
        .filter(|function| text(*function, code) == Some("str"))
        .and_then(|_| value.child_by_field_name("arguments"))
        .filter(|arguments| arguments.named_child_count() == 1)
        .and_then(|arguments| arguments.named_child(0));
    argument.unwrap_or(value)
}

/// Value of the dictionary pair `node` if its key is the string `key`.
fn pair_value<'t>(node: Node<'t>, key: &str, code: &str) -> Option<Node<'t>> {
    let named = node.kind() == "pair"
        && unquote(text(node.child_by_field_name("key")?, code)?) == Some(key);
    node.child_by_field_name("value").filter(|_| named)
}

fn text<'c>(node: Node, code: &'c str) -> Option<&'c str> {
    node.utf8_text(code.as_bytes()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_containers() {
        let code = r#"
import os
HOST = os.getenv("HOST", "x")
def job(settings):
    return {"spec": {"containers": [{"image": i, "env": [
        {"name": "TOPIC", "value": settings.TOPIC},
        {"name": "ID", "value": str(os.environ.get("ID"))},
        {"name": "FIELD", "valueFrom": {}},
    ]}]}, "env": "prod"}
"#;
        let got = env_use(code);
        assert_eq!(got.reads.into_iter().collect::<Vec<_>>(), ["HOST", "ID"]);
        let want = [
            ("TOPIC", "settings.TOPIC"),
            ("ID", "os.environ.get(\"ID\")"),
        ];
        assert_eq!(
            got.containers,
            [want.map(|(n, v)| (n.to_string(), v.to_string())).to_vec()]
        );
        assert_eq!(env_use("print('env')"), EnvUse::default());
        let environs = env_use("from environs import env\nX = env.str('X')\n");
        assert_eq!(environs.reads.into_iter().collect::<Vec<_>>(), ["X"]);
    }
}
