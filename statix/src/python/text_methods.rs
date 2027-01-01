//! What the methods of Python that make a text of another one give, and the `%` on a text.

use models::ir::ast::Expr;

use super::parser::KEYWORD;
use crate::text_calls::{TEXT_CALL, TextMethod};

/// Stands for a part that has no name.
const UNKNOWN: &str = "{unknown()}";

pub(super) fn text_method(name: &str) -> Option<TextMethod> {
    Some(match name.strip_prefix(TEXT_CALL).unwrap_or(name) {
        "format" => format,
        "%" => |text, args| Some(percent(text, args).unwrap_or_default()),
        "+" => |text, args| Some(plus(text, args)),
        "replace" => replace,
        "join" => join,
        "strip" => |text, args| strip(text, args, |t, c| t.trim_matches(c)),
        "lstrip" => |text, args| strip(text, args, |t, c| t.trim_start_matches(c)),
        "rstrip" => |text, args| strip(text, args, |t, c| t.trim_end_matches(c)),
        "removesuffix" => |text, args| match args {
            [Expr::Literal(end)] => Some(vec![literal(text.strip_suffix(&**end).unwrap_or(text))]),
            _ => None,
        },
        _ => return None,
    })
}

fn literal(text: impl Into<String>) -> Expr {
    Expr::Literal(text.into())
}

/// `text + a + b`. A number is no text, as in `offset += limit`: its sum is unknown.
// ponytail: `"1"` is taken for one too, as the value of both is the text.
fn plus(text: &str, args: &[Expr]) -> Vec<Expr> {
    match text.parse::<f64>() {
        Ok(_) => vec![],
        Err(_) => [&[literal(text)], args].concat(),
    }
}

/// The argument `name=value`, also of a dictionary.
fn named<'a>(name: &str, args: &'a [Expr]) -> Option<&'a Expr> {
    let fields = args.iter().filter_map(|arg| match arg {
        Expr::StructLiteral { type_name, fields } if type_name.is_some() => Some(fields),
        _ => None,
    });
    let mut fields = fields.flatten();
    fields.find(|(key, _)| key == name).map(|(_, value)| value)
}

/// `"{}/{0}/{name}/{{}}".format(..)`. A field without a known value or with a format that changes
/// the value stays as it is: a hole. That of an f-string is one of those.
fn format(text: &str, args: &[Expr]) -> Option<Vec<Expr>> {
    let is_named = |arg: &&Expr| matches!(arg, Expr::StructLiteral { type_name, .. } if type_name.as_deref() == Some(KEYWORD));
    let positional: Vec<_> = args.iter().take_while(|arg| !is_named(arg)).collect();
    let (mut parts, mut known, mut automatic) = (Vec::new(), String::new(), 0..);
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        let (before, brace) = (&rest[..at], &rest[at..=at]);
        known += before;
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix(brace) {
            known += brace;
            rest = after;
            continue;
        }
        let (field, after) = rest.split_once('}').filter(|_| brace == "{")?;
        rest = after;
        let (name, format) = field.split_at(field.find([':', '!']).unwrap_or(field.len()));
        // An object that takes the text from its constructor marks the names in it.
        let name = name.rsplit_once("().").map_or(name, |(_, name)| name);
        let at = match name {
            "" => automatic.next(),
            name => name.parse().ok(),
        };
        let value = match at {
            Some(at) => positional.get(at).copied(),
            None => named(name, args),
        };
        let is_plain = matches!(format, "" | ":" | ":s" | ":d" | "!s");
        parts.push(literal(std::mem::take(&mut known)));
        let hole = || literal(format!("{{{field}}}"));
        parts.push(value.filter(|_| is_plain).cloned().unwrap_or_else(hole));
    }
    parts.push(literal(known + rest));
    Some(parts)
}

/// `"%s/%d" % (a, b)`, `"%s" % a` and `"%(name)s" % {"name": a}`. `None` if it is no such text, as
/// in `10 % 3`.
fn percent(text: &str, args: &[Expr]) -> Option<Vec<Expr>> {
    let values: Vec<_> = match args {
        [Expr::StructLiteral { type_name, fields }] => {
            let is_tuple = type_name.is_none();
            let values = fields.iter().map(|(_, value)| value);
            values.filter(|_| is_tuple).collect()
        }
        args => args.iter().collect(),
    };
    let mut values = values.into_iter();
    let (mut parts, mut known) = (Vec::new(), String::new());
    let mut rest = text;
    while let Some((before, spec)) = rest.split_once('%') {
        known += before;
        if let Some(after) = spec.strip_prefix('%') {
            known.push('%');
            rest = after;
            continue;
        }
        let (name, format) = match spec.strip_prefix('(') {
            Some(named) => named.split_once(')').map(|(n, rest)| (Some(n), rest))?,
            None => (None, spec),
        };
        let conversion = format.find(|c: char| c.is_ascii_alphabetic())?;
        let is_flag = |c: char| c.is_ascii_digit() || "#- +.*".contains(c);
        if !format[..conversion].chars().all(is_flag) {
            return None;
        }
        let (format, after) = format.split_at(conversion + 1);
        rest = after;
        let value = match name {
            Some(name) => named(name, args),
            None => values.next(),
        };
        let is_plain = matches!(format, "s" | "d" | "i");
        parts.push(literal(std::mem::take(&mut known)));
        parts.push(
            value
                .filter(|_| is_plain)
                .cloned()
                .unwrap_or(literal(UNKNOWN)),
        );
    }
    parts.push(literal(known + rest));
    values.next().is_none().then_some(parts)
}

/// `text.replace(old, new)`. The names in holes stay.
// ponytail: the value of a hole is not known here, so `old` in it stays too.
fn replace(text: &str, args: &[Expr]) -> Option<Vec<Expr>> {
    let (old, new, count) = match args {
        [Expr::Literal(old), new] => (old, new, usize::MAX),
        [Expr::Literal(old), new, Expr::Literal(count)] => (old, new, count.parse().ok()?),
        _ => return None,
    };
    // The same hole can stand for another value.
    if old.is_empty() || old.starts_with('{') && old.contains("()") {
        return None;
    }
    let is_in_hole =
        |at: usize| !old.contains('{') && text[..at].rfind('{') > text[..at].rfind('}');
    let (mut parts, mut end) = (Vec::new(), 0);
    let found = text
        .match_indices(old.as_str())
        .filter(|(at, _)| !is_in_hole(*at));
    for (at, _) in found.take(count) {
        parts.extend([literal(&text[end..at]), new.clone()]);
        end = at + old.len();
    }
    parts.push(literal(&text[end..]));
    Some(parts)
}

/// `"/".join([a, b])`.
fn join(separator: &str, args: &[Expr]) -> Option<Vec<Expr>> {
    Some(match args {
        [Expr::StructLiteral { type_name, fields }] if type_name.is_none() => {
            let parts = fields.iter().map(|(_, value)| value.clone());
            let parts = parts.flat_map(|value| [literal(separator), value]);
            parts.skip(1).collect()
        }
        // The elements are not known.
        [Expr::Literal(hole)] if hole.starts_with('{') => vec![literal(hole)],
        [Expr::Empty] => vec![],
        _ => vec![literal(UNKNOWN)],
    })
}

type Trim = for<'t> fn(&'t str, &[char]) -> &'t str;

fn strip(text: &str, args: &[Expr], trim: Trim) -> Option<Vec<Expr>> {
    let chars: Vec<char> = match args {
        [] => " \t\r\n".chars().collect(),
        // Not known.
        [Expr::Literal(hole)] if hole.starts_with('{') => return Some(vec![literal(text)]),
        [Expr::Literal(chars)] => chars.chars().collect(),
        _ => return None,
    };
    Some(vec![literal(trim(text, &chars))])
}

#[cfg(test)]
mod tests {
    use crate::{
        callables::CallableLookup,
        python::{matcher::PythonCallableMatcher, parser::parse_expression},
        symbolic::{AnalysisContext, SymbolicEvaluator},
    };
    use models::{ParsedCallable, ir::ast::Expr};
    use std::collections::HashMap;

    /// The value of `code`, where `H` is `beta`, `E` is `{a}`, `P` is a parameter and `X` is not
    /// known.
    fn value(code: &str, exact: bool) -> Expr {
        let callables: HashMap<String, ParsedCallable> = HashMap::new();
        let matcher = PythonCallableMatcher::new();
        let mut context = AnalysisContext::new(
            &callables as &dyn CallableLookup,
            std::sync::Arc::new(matcher),
        );
        context.exact = exact;
        let env = [
            ("H", Expr::Literal("beta".to_string())),
            ("E", Expr::Literal("{a}".to_string())),
            ("P", Expr::Var("P".to_string())),
            ("X", Expr::Empty),
        ];
        let env = env.map(|(name, value)| (name.to_string(), (None, value)));
        let expr = parse_expression(code).expect("an expression");
        SymbolicEvaluator::eval_expression(&expr, &context, &env.into())
    }

    #[test]
    fn texts_with_known_and_unknown_parts() {
        for (code, expected) in [
            ("'{}/{}'.format(H, 1)", "beta/1"),
            ("'{1}/{0}/{1}'.format(1, H)", "beta/1/beta"),
            ("'{h}/{x}'.format(1, h=H, x='a')", "beta/a"),
            ("'{:s}{:d}{!s}'.format(H, 1, 2)", "beta12"),
            ("'{{{}}}/{{x}}'.format(H)", "{beta}/{x}"),
            ("'{}/{:05d}/{}'.format(H, 1, 2)", "beta/{:05d}/2"),
            ("'{}/{}'.format(P, X)", "{P}/{X}"),
            ("'{}/{}'.format(a.b, f(1))", "{a.b}/{unknown()}"),
            ("'{}/x'.format(os.environ['A'])", "{os.environ[\"A\"]}/x"),
            ("'{__init__().h}/{__init__().}'.format(1, h=H)", "beta/1"),
            ("'/a/'.rstrip(X)", "/a/"),
            ("'{}/a'.format(f(1)).replace(f(2), 'b')", "{unknown()}/a"),
            ("'{}/a'.format(f(1).H)", "{unknown()}/a"),
            ("'{}/{}/{x}'.format(H)", "beta/{}/{x}"),
            ("'{}/{}'.format(H, *args)", "beta/{}"),
            ("'{}/{h}'.format(E, h=H)", "{a}/beta"),
            ("(X + '/{}').format(H)", "{X}/beta"),
            ("'{}/x'.format(H + '/a')", "beta/a/x"),
            ("'%s/%d' % (H, 1)", "beta/1"),
            ("'%s/%s' % (X, P)", "{X}/{P}"),
            ("'%(h)s/%(x)s' % {'h': H}", "beta/{unknown()}"),
            ("'%s/50%%' % H", "beta/50%"),
            ("'%05d/%s' % (1, H)", "{unknown()}/beta"),
            ("'z:z'.replace('z', H)", "beta:beta"),
            ("'z:z'.replace('z', H, 1)", "beta:z"),
            (
                "'{z}/z/{id}'.replace('z', H).replace('{id}', X)",
                "{z}/beta/{X}",
            ),
            ("'a'.replace(X, H)", "a"),
            ("'/a//'.rstrip('/')", "/a"),
            ("'/a//'.removesuffix('/')", "/a/"),
            ("'/a'.removesuffix('/')", "/a"),
            ("'/a/'.strip('/')", "a"),
            ("'/'.join([H, X, 'a'])", "beta/{X}/a"),
            ("'/' + '-'.join(ids)", "/{ids}"),
            ("'/' + '-'.join(str(x) for x in ids)", "/{unknown()}"),
        ] {
            assert_eq!(
                value(code, false),
                Expr::Literal(expected.to_string()),
                "{code}"
            );
        }
    }

    #[test]
    fn no_texts() {
        for code in [
            "10 % 3",
            "X % 3",
            "'%s' % (H, 1)",
            "X.format(H)",
            "date.today().replace(day=1)",
            "X.replace('a', 'b')",
        ] {
            assert_eq!(value(code, false), Expr::Empty, "{code}");
        }
        assert_eq!(
            value("'{'.format(H)", false),
            Expr::Literal("{".to_string())
        );
    }

    #[test]
    fn exact_texts_have_no_unknown_part() {
        for code in [
            "'{}/{}'.format(H, X)",
            "'%s/%s' % (H, X)",
            "'a'.replace(X, H)",
            "'/'.join([H, X])",
            "'/'.join(ids)",
        ] {
            let value = value(code, true);
            assert!(matches!(value, Expr::Concat(..) | Expr::Empty), "{code}");
        }
        let known = Expr::Literal("beta/1".to_string());
        assert_eq!(value("'{}/%s'.format(H) % 1", true), known);
    }
}
