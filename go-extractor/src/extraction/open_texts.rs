//! Texts that are known in part. In a scope with open parts `"stock." + s` is a text, with marks
//! around its source `s`.

use std::collections::HashMap;

use models::OPEN_PART;
use statix::strings::{UNKNOWN_END, joined_text};
use tree_sitter::Node;

use super::{
    call_statements::MARK,
    shared::{apply_sprintf, evaluate_expression_node},
    source_form::is_literal_node,
};

/// Behind the first mark of a part that is not the name of a parameter.
pub(super) const OPEN: char = '\u{3}';
/// A quote in the source of a part, which does not end the text.
const QUOTE: &str = "\u{4}";

/// Is a text in `scope` also one if only a part of it is known? The name `OPEN_PART` in it says so.
pub(super) fn has_open_parts(scope: &HashMap<String, String>) -> bool {
    scope.contains_key(OPEN_PART)
}

/// The value of `node`, which is a part of a text.
pub(super) fn part(node: Node, code: &str, scope: &HashMap<String, String>) -> String {
    let value = evaluate_expression_node(node, code, scope);
    let is_open = has_open_parts(scope) && !is_literal_node(node, code, scope);
    if is_open { open(&value) } else { value }
}

/// `source` as a part without a known value.
pub(super) fn open(source: &str) -> String {
    let source = without_marks(source).replace('"', QUOTE);
    format!("{MARK}{OPEN}{source}{MARK}")
}

pub(super) fn without_marks(text: &str) -> String {
    text.replace([MARK, OPEN], "").replace(QUOTE, "\"")
}

/// `text` with what `given` tells for the names of parameters, and `OPEN_PART` for what is open.
pub(super) fn filled(text: &str, given: impl Fn(&str) -> Option<String>) -> String {
    let parts = text.split(MARK).enumerate();
    let text = parts.fold(String::new(), |text, (at, part)| match at % 2 {
        0 => joined_text(&text, part),
        _ => joined_text(&text, given(part).as_deref().unwrap_or(OPEN_PART)),
    });
    text.replace(UNKNOWN_END, OPEN_PART)
}

/// The text of `fmt.Sprintf(format, args..)` with open parts. A width or `%q` changes an argument,
/// and other verbs do not tell which one they take.
pub(super) fn formatted(format: &str, args: &[String]) -> String {
    let directives = format.replace("%%", "");
    let is_flag = |c: char| c.is_ascii_digit() || "+-#. ".contains(c);
    let is_known = |d: &str| {
        d.trim_start_matches(is_flag)
            .starts_with(['s', 'd', 'v', 'q'])
    };
    let mut verbs = directives.split('%').skip(1);
    let is_spread = args.iter().any(|arg| arg.ends_with("...\u{2}"));
    if is_spread || format.contains(MARK) || !verbs.clone().all(is_known) {
        return open(&apply_sprintf(format, args));
    }
    let is_plain = verbs.all(|verb| verb.starts_with(['s', 'd', 'v']));
    let text = |arg: &String| if is_plain { arg.clone() } else { open(arg) };
    apply_sprintf(format, &args.iter().map(text).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_with_open_parts() {
        let args = ["low".to_string(), open("s")];
        for (format, text) in [
            ("stock.%s.%d", "stock.low.{?}"),
            ("%v%%.x", "low%.x"),
            ("a.%5s.%s", "a.{?}.{?}"),
            ("a.%q.%.2f", "{?}"),
            ("a.%[2]s", "{?}"),
            ("a.%x.%s", "{?}"),
            ("a.%", "{?}"),
            ("\u{2}f(%s)\u{2}.%s", "{?}"),
        ] {
            let found = filled(&formatted(format, &args), |_| None);
            assert_eq!(found, text, "{format}");
        }
        let spread = formatted("stock.%s.a%s", &[open("names...")]);
        assert_eq!(filled(&spread, |_| None), "{?}");
    }
}
