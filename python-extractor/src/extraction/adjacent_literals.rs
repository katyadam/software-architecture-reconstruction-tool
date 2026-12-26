//! Adjacent literals are one text in Python: `"/a" "/b"` is `"/a/b"`.

use std::sync::OnceLock;

use statix::{python::ts_language, util::named_operands};
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator};

const ADJACENT: &str =
    "[(parenthesized_expression (concatenated_string)) (concatenated_string)] @whole";

/// `code` with one literal for adjacent ones and no parentheses around it. Spaces fill the rest,
/// so that offsets stay valid in the file. `None` if there is nothing to join.
pub(crate) fn with_joined_literals(code: &str, root: Node) -> Option<String> {
    static QUERY: OnceLock<Option<Query>> = OnceLock::new();
    let query = QUERY
        .get_or_init(|| Query::new(&ts_language(), ADJACENT).ok())
        .as_ref()?;
    let mut cursor = QueryCursor::new();
    let mut found = cursor.matches(query, root, code.as_bytes());
    let (mut joined, mut end) = (String::new(), 0);
    while let Some(found) = found.next() {
        let whole = found.captures[0].node;
        // Outer nodes come first.
        if whole.start_byte() < end {
            continue;
        }
        let Some(literal) = one_literal(whole, code) else {
            continue;
        };
        joined += &code[end..whole.start_byte()];
        end = whole.end_byte();
        // `return("a" "b")`
        if joined.ends_with(|c: char| c.is_alphanumeric()) {
            joined.push(' ');
        }
        joined += &literal;
        joined.extend(std::iter::repeat_n(' ', end - joined.len()));
    }
    (end > 0).then(|| joined + &code[end..])
}

/// `None` if one literal cannot hold the text without escapes.
fn one_literal(whole: Node, code: &str) -> Option<String> {
    let mut adjacent = whole;
    if whole.kind() == "parenthesized_expression" {
        adjacent = *named_operands(whole).first()?;
    }
    let (mut text, mut quotes) = (String::new(), ['"', '\'']);
    let (mut has_holes, mut has_braces) = (false, false);
    for part in named_operands(adjacent) {
        let tokens: Vec<Node> = part.children(&mut part.walk()).collect();
        let [start, .., end] = tokens[..] else {
            return None;
        };
        let content = &code[start.end_byte()..end.start_byte()];
        let start = &code[start.byte_range()];
        if text.is_empty() && start.ends_with('\'') {
            quotes = ['\'', '"'];
        }
        if content.contains(['{', '}']) {
            match start.contains(['f', 'F']) {
                true => has_holes = true,
                false => has_braces = true,
            }
        }
        text += content;
    }
    let quote = quotes.into_iter().find(|quote| !text.contains(*quote))?;
    let prefix = if has_holes { "f" } else { "" };
    let fits = !text.contains('\n') && !(has_holes && has_braces);
    fits.then(|| format!("{prefix}{quote}{text}{quote}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(code: &str) -> Option<String> {
        let tree = statix::util::get_python_tree(code);
        with_joined_literals(code, tree.root_node())
    }

    #[test]
    fn adjacent_literals_are_one() {
        for (code, want) in [
            ("f('/a' '/b')", "f('/a/b')"),
            ("f('/a''/b')", "f('/a/b')"),
            ("f(k='a' \"b\" 'c', x=1)", "f(k='abc', x=1)"),
            ("x = '' 'a'", "x = 'a'"),
            ("x = r'\\d' u'b'", "x = '\\db'"),
            ("x = 'a' \\\n  'b'\ny = 1", "x = 'ab'\ny = 1"),
            ("x = ('a'  # it's\n  'b'\n)\ny = 1", "x = 'ab'\ny = 1"),
            (
                "def f(a=('a'\n  'b'), c=1): pass",
                "def f(a='ab', c=1): pass",
            ),
            ("'a' 'b'.f()", "'ab'.f()"),
            ("def f():\n  return('a' 'b')", "def f():\n  return 'ab'"),
            ("x = 'é' 'b'; y = 1", "x = 'éb'; y = 1"),
            // Quotes that the text does not have.
            ("x = 'a' \"it's\"", "x = \"ait's\""),
            ("x = \"\"\"a\"\"\" 'b'", "x = \"ab\""),
            // Holes stay holes, other braces do not become any.
            ("x = 'a' f'{b}' '/c'", "x = f'a{b}/c'"),
            ("x = f'a' '/{b}'", "x = 'a/{b}'"),
            ("x = f\"{'a' 'b'}\"", "x = f\"{'ab'}\""),
        ] {
            let got = joined(code).unwrap_or_default();
            let without_fill = |text: &str| text.replace(' ', "");
            assert_eq!(without_fill(&got), without_fill(want), "{got}");
            assert_eq!(got.len(), code.len(), "{got}");
            let tree = statix::util::get_python_tree(&got);
            assert!(!tree.root_node().has_error(), "{got}");
        }
    }

    #[test]
    fn other_code_stays() {
        for code in [
            "f('a', 'b')",
            "x = ('a',\n  'b')",
            "x = 'a' + 'b'",
            "x = f'{a}' '/{b}'",
            "x = 'a' \"\"\"b\nc\"\"\"",
            "x = \"it's\" '\"'",
        ] {
            assert_eq!(joined(code), None);
        }
    }

    /// Each place reads the source of a literal in its own way.
    #[test]
    fn one_text_in_every_place() {
        let code = "\
@app.route('/items' '/list')
def items(base='http://b' ':80', path=('/a'
        '/b')): pass

router = APIRouter(prefix='/v' '1')

class Settings:
    url = 'http://' 'b'
";
        let file = crate::extraction::parse::extract_syntactic(code, "a.py").unwrap();
        assert_eq!(file.endpoints[0].uri, "/items/list");
        let parameters = &file.callables[0].metadata.parameters;
        let defaults = parameters.iter().map(|p| p.initial_value.as_deref());
        let defaults: Vec<_> = defaults.flatten().collect();
        assert_eq!(defaults, ["'http://b:80'", "'/a/b'"]);
        let router = file
            .assignments
            .values()
            .find(|a| a.variable_name == "router");
        assert_eq!(
            router.unwrap().value.replace(' ', ""),
            "APIRouter(prefix='/v1')"
        );
        let field = &file.entities[0].fields[0];
        assert_eq!(field.initial_value.as_deref(), Some("'http://b'"));
        // Offsets are those of the file.
        let class = code.find("class").unwrap();
        let call = file.call_statements.last().unwrap();
        assert!((call.call_span.end_byte as usize) < class);
    }
}
