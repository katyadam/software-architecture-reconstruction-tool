//! Python environment lookups: `os.environ["X"]`, `os.environ.get("X", d)`, `os.getenv("X", d)`.

use tree_sitter::{Node, Parser};

use crate::env_lookup::EnvLookup;
use crate::strings::unquote;
use crate::util::named_operands;

/// The lookup `node` stands for, also inside `str(..)`, `lookup or "d"` and
/// `"d" if lookup is None else lookup`.
pub fn env_lookup(mut node: Node, code: &str) -> Option<EnvLookup> {
    while node.kind() == "parenthesized_expression" {
        node = *named_operands(node).first()?;
    }
    match node.kind() {
        "subscript" => subscript_lookup(node, code),
        "call" => call_lookup(node, code),
        "boolean_operator" if text(field(node, "operator")?, code) == "or" => {
            let mut lookup = env_lookup(field(node, "left")?, code)?;
            // `""` is false: the right side is used.
            lookup.default = lookup.default.filter(|d| !d.is_empty());
            Some(with_default(lookup, field(node, "right")?, code))
        }
        "conditional_expression" => conditional_lookup(node, code),
        _ => None,
    }
}

/// `env_lookup` of an expression given as text. Stored constants lack an outer quote,
/// as in `d' if os.getenv('X') is None else os.getenv('X')` or `os.getenv('X') or 'd`: it is put
/// back.
pub fn env_lookup_in(expression: &str) -> Option<EnvLookup> {
    if !mentions_env(expression) {
        return None;
    }
    [("", ""), ("'", ""), ("\"", ""), ("", "'"), ("", "\"")]
        .iter()
        .find_map(|(before, after)| parse(&format!("{before}{}{after}", expression.trim())))?
}

/// Cheap test before parsing.
pub fn mentions_env(code: &str) -> bool {
    code.contains("environ") || code.contains("getenv")
}

/// Outer `None`: not one Python expression.
fn parse(code: &str) -> Option<Option<EnvLookup>> {
    let mut parser = Parser::new();
    parser.set_language(&super::ts_language()).ok()?;
    let tree = parser.parse(code, None)?;
    let root = tree.root_node();
    if root.has_error() || root.named_child_count() != 1 {
        return None;
    }
    Some(env_lookup(root.named_child(0)?.named_child(0)?, code))
}

fn subscript_lookup(node: Node, code: &str) -> Option<EnvLookup> {
    if !is_environ(text(field(node, "value")?, code)) {
        return None;
    }
    let name = string(field(node, "subscript")?, code)?;
    Some(EnvLookup::of(&name))
}

/// `lookup` with the default `value`, if it has none yet.
fn with_default(mut lookup: EnvLookup, value: Node, code: &str) -> EnvLookup {
    if lookup.default.is_none() {
        lookup.default = string(value, code);
        let is_open = lookup.default.is_none() && value.kind() != "none";
        let open = || is_open.then(|| text(value, code).to_string());
        lookup.open_default = lookup.open_default.or_else(open);
    }
    lookup
}

fn conditional_lookup(node: Node, code: &str) -> Option<EnvLookup> {
    let [value, condition, otherwise] = named_operands(node)[..] else {
        return None;
    };
    let lookup = with_default(env_lookup(otherwise, code)?, value, code);
    let tested = condition.named_child(0)?;
    let test = code.get(tested.end_byte()..condition.end_byte())?;
    let is_unset = condition.kind() == "not_operator"
        || matches!(
            test.split_whitespace().collect::<Vec<_>>()[..],
            ["is" | "==", "None"]
        );
    (is_unset && env_lookup(tested, code)?.name == lookup.name).then_some(lookup)
}

fn call_lookup(node: Node, code: &str) -> Option<EnvLookup> {
    let args = named_operands(field(node, "arguments")?);
    let function = text(field(node, "function")?, code);
    if function == "str" {
        return env_lookup(*args.first()?, code).filter(|_| args.len() == 1);
    }
    let reads_env = matches!(function, "os.getenv" | "getenv")
        || function.strip_suffix(".get").is_some_and(is_environ);
    if !reads_env {
        return None;
    }
    let lookup = EnvLookup::of(&string(*args.first()?, code)?);
    let default = args.iter().skip(1).find_map(|arg| match arg.kind() {
        "keyword_argument" if text(field(*arg, "name")?, code) != "default" => None,
        "keyword_argument" => field(*arg, "value"),
        _ => Some(*arg),
    });
    Some(match default {
        Some(default) => with_default(lookup, default, code),
        None => lookup,
    })
}

fn is_environ(object: &str) -> bool {
    matches!(object, "os.environ" | "environ")
}

fn string(node: Node, code: &str) -> Option<String> {
    let literal = node.kind() == "string";
    unquote(text(node, code))
        .filter(|_| literal)
        .map(str::to_string)
}

fn field<'t>(node: Node<'t>, name: &str) -> Option<Node<'t>> {
    node.child_by_field_name(name)
}

fn text<'c>(node: Node, code: &'c str) -> &'c str {
    node.utf8_text(code.as_bytes()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(expression: &str) -> Option<(String, Option<String>)> {
        env_lookup_in(expression).map(|l| (l.name, l.default))
    }

    #[test]
    fn default_that_is_no_literal_is_open() {
        let has_default = |form: &str| env_lookup_in(form).map(|l| l.has_default());
        for form in [
            "os.getenv('X', DEF)",
            "os.getenv('X', default=DEF)",
            "os.getenv('X') or DEF",
            "os.getenv('X', '') or DEF",
            "DEF if os.getenv('X') is None else os.getenv('X')",
            "os.getenv('X', 'd')",
        ] {
            assert_eq!(has_default(form), Some(true), "{form}");
        }
        for form in [
            "os.environ['X']",
            "os.getenv('X', None)",
            "os.getenv('X', '')",
            "os.getenv('X') or None",
            "os.getenv('X', validate=check)",
        ] {
            assert_eq!(has_default(form), Some(false), "{form}");
        }
    }

    #[test]
    fn lookup_forms() {
        let with = |d: Option<&str>| Some(("X".to_string(), d.map(str::to_string)));
        for form in [
            "os.environ['X']",
            "os.environ.get(\"X\")",
            "environ.get('X', None)",
            "os.getenv('X')",
            "str(os.environ.get(\n  'X'\n))",
        ] {
            assert_eq!(read(form), with(None), "{form}");
        }
        for form in [
            "os.environ.get('X', 'd')",
            "getenv('X', default=\"d\")",
            "os.getenv('X',  # note\n 'd')",
            "os.getenv('X', \\\n default='d')",
            "('d' if os.getenv('X') is None \\\n else os.getenv('X'))",
            "os.getenv('X') or 'd'",
            "os.getenv('X', '') or 'd'",
            "'d' if not os.getenv('X') else os.getenv('X')",
            "'d' if os.getenv('X') is None else os.getenv('X')",
            "d\" if os.getenv('X') is None else os.getenv('X')",
            "os.getenv('X') or 'd",
        ] {
            assert_eq!(read(form), with(Some("d")), "{form}");
        }
        for form in [
            "os.environ.get(name)",
            "os.environ.get('X') + '/a'",
            "config.get('X')",
            "int(os.getenv('X'))",
            "'d' if os.getenv('X') == 'prod' else os.getenv('X')",
            "'d' if os.getenv('X') is not None else os.getenv('X')",
            "'d' if os.getenv('Y') is None else os.getenv('X')",
            "'os.environ'",
        ] {
            assert_eq!(read(form), None, "{form}");
        }
    }
}
