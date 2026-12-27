//! Calls of `String` methods as concatenations: `String.format`, `String.valueOf` and those that
//! give the text of their object.

use models::ir::ast::Expr;

use super::{matcher::simple_name, uri_calls::built};
use crate::expr::{concat_call, is_text};

/// `String.format("http://a/%s", id)` as a concatenation of literals and arguments, and `url.trim()`
/// or `String.valueOf(url)` as one of `url` alone; `None` for any other call and for a format that
/// is not a literal. `type_of`: the type of a variable.
pub(super) fn as_concat(
    name: &str,
    receiver: Option<&Expr>,
    args: &[Expr],
    type_of: impl Fn(&str) -> Option<String>,
) -> Option<Expr> {
    let object = receiver?;
    let is_string = || match object {
        Expr::Var(variable) => {
            type_of(variable).is_some_and(|t| matches!(simple_name(&t), "String" | "URI" | "URL"))
        }
        object => is_text(object),
    };
    let is_static = matches!(object, Expr::Var(class) if class == "String");
    let text = match (name, args) {
        ("format", [Expr::Literal(format), args @ ..]) if is_static => pieces(format, args)?,
        // `a + b` can be a number.
        ("valueOf", [Expr::Concat(..)]) => return None,
        ("valueOf", [text]) if is_static => vec![text.clone()],
        ("trim" | "strip" | "intern", []) => vec![match object {
            Expr::Literal(text) => Expr::Literal(text.trim().to_string()),
            object => object.clone(),
        }],
        ("toString", []) if is_string() => vec![object.clone()],
        ("concat", [text]) if matches!(object, Expr::Call { .. }) || is_string() => {
            vec![object.clone(), text.clone()]
        }
        ("toUriString" | "toUri" | "toString", []) => built(object)?,
        _ => return None,
    };
    Some(concat_call(text))
}

/// Text and arguments in order. `None` if a specifier has no argument.
fn pieces(format: &str, args: &[Expr]) -> Option<Vec<Expr>> {
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut ordinary = args.iter();
    let mut last = None;
    let mut rest = format;
    while let Some((before, spec)) = rest.split_once('%') {
        text.push_str(before);
        let end = spec.find(|c: char| c.is_alphabetic() || c == '%')?;
        let conversion = spec[end..].chars().next()?;
        rest = &spec[end + conversion.len_utf8()..];
        match conversion {
            '%' => text.push('%'),
            'n' => text.push('\n'),
            _ => {
                let flags = &spec[..end];
                last = match flags.split_once('$') {
                    Some((position, _)) => {
                        args.get(position.parse::<usize>().ok()?.checked_sub(1)?)
                    }
                    None if flags.contains('<') => last,
                    None => ordinary.next(),
                };
                // `%tF`: a date conversion has a second character.
                if matches!(conversion, 't' | 'T') {
                    rest = rest.get(1..)?;
                }
                pieces.push(Expr::Literal(std::mem::take(&mut text)));
                pieces.push(last?.clone());
            }
        }
    }
    text.push_str(rest);
    pieces.push(Expr::Literal(text));
    Some(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(format: &str, args: &[&str]) -> Option<String> {
        let args: Vec<Expr> = args.iter().map(|a| Expr::Var(a.to_string())).collect();
        let pieces = pieces(format, &args)?;
        Some(
            pieces
                .iter()
                .map(|piece| match piece {
                    Expr::Literal(text) => text.clone(),
                    Expr::Var(name) => format!("{{{name}}}"),
                    other => format!("{other:?}"),
                })
                .collect(),
        )
    }

    #[test]
    fn specifiers_take_their_arguments() {
        for (format, args, expected) in [
            (
                "http://a/%s/b/%d",
                vec!["x", "y"],
                Some("http://a/{x}/b/{y}"),
            ),
            ("/%2$s/%1$s", vec!["x", "y"], Some("/{y}/{x}")),
            ("/%05d?q=100%%", vec!["x"], Some("/{x}?q=100%")),
            ("/%s/%<s/%s", vec!["x", "y"], Some("/{x}/{x}/{y}")),
            ("/daily/%tF", vec!["x"], Some("/daily/{x}")),
            ("/plain", vec![], Some("/plain")),
            ("/%s/%s", vec!["x"], None),
            ("/100%", vec![], None),
        ] {
            assert_eq!(text(format, &args).as_deref(), expected, "{format}");
        }
    }
}
