use std::collections::{HashMap, HashSet};

use models::{
    ParsedCallable,
    ir::ast::{Expr, Stmt},
};
use statix::strings::joined_text;

use super::shared::{apply_sprintf, evaluate_expression_text};

/// Upper bound on nested call-text expansions. Real URL helpers in Go
/// services nest a few calls deep at most.
const MAX_CALL_TEXT_DEPTH: usize = 16;
/// Most calls that are followed for one text: helpers that call others twice double them.
const MAX_CALLS: usize = 1_000;

/// The functions and the package-level names that the code of a package sees.
#[derive(Clone, Copy)]
pub(super) struct Package<'a> {
    pub(super) callables: &'a [ParsedCallable],
    pub(super) globals: &'a HashMap<String, String>,
}

/// What is being expanded on the current evaluation path.
///
/// `callables` stops a function from reaching itself through its body.
/// `expressions` stops call text from reaching itself through its arguments,
/// which happens before any callable is entered: a self-referential
/// accumulator such as `db.doc = AppendHeader(db.doc, bsontype.Array, key)`
/// binds `db.doc` to call text that has `db.doc` as an argument again.
struct Visiting<'a> {
    /// A function reads these, not the names of its caller.
    globals: &'a HashMap<String, String>,
    callables: HashSet<String>,
    expressions: HashSet<String>,
    calls_left: usize,
}

pub(super) fn evaluate_call_text(
    expression: &str,
    Package { callables, globals }: Package,
    scope: &HashMap<String, String>,
) -> Option<String> {
    let mut visiting = Visiting {
        globals,
        callables: HashSet::new(),
        expressions: HashSet::new(),
        calls_left: MAX_CALLS,
    };
    evaluate_call_text_inner(expression, callables, scope, &mut visiting)
        .or_else(|| evaluate_embedded_call(expression, callables, scope, &mut visiting))
        // Else a variable could have kept an older value.
        .filter(|_| visiting.calls_left > 0)
}

fn evaluate_embedded_call(
    expression: &str,
    callables: &[ParsedCallable],
    scope: &HashMap<String, String>,
    visiting: &mut Visiting,
) -> Option<String> {
    for (open, character) in expression.char_indices() {
        if character != '(' {
            continue;
        }
        let name_start = expression[..open]
            .char_indices()
            .rev()
            .find(|(_, character)| !is_callable_name_character(*character))
            .map(|(index, character)| index + character.len_utf8())
            .unwrap_or(0);
        if name_start == open {
            continue;
        }
        let Some(close) = matching_parenthesis(expression, open) else {
            continue;
        };
        let candidate = &expression[name_start..=close];
        let Some(value) = evaluate_call_text_inner(candidate, callables, scope, visiting) else {
            continue;
        };

        let mut resolved = String::with_capacity(expression.len() + value.len());
        resolved.push_str(&expression[..name_start]);
        resolved.push_str(&value);
        resolved.push_str(&expression[close + 1..]);
        return Some(resolved);
    }
    None
}

fn is_callable_name_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '.')
}

fn matching_parenthesis(expression: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote = None;
    for (offset, character) in expression[open..].char_indices() {
        match character {
            '"' | '`' if quote.is_none() => quote = Some(character),
            character if quote == Some(character) => quote = None,
            '(' if quote.is_none() => depth += 1,
            ')' if quote.is_none() => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn evaluate_call_text_inner(
    expression: &str,
    callables: &[ParsedCallable],
    scope: &HashMap<String, String>,
    visiting: &mut Visiting,
) -> Option<String> {
    let expression = expression.trim();
    let (name, arguments) = expression.split_once('(')?;
    let arguments = arguments.strip_suffix(')')?;
    // `expressions` holds exactly the call texts on the current path, so its
    // size is the nesting depth. Text that grows on every expansion never
    // repeats a key, so the depth cap is what bounds it.
    if visiting.expressions.len() >= MAX_CALL_TEXT_DEPTH
        || !visiting.expressions.insert(expression.to_string())
    {
        return None;
    }
    let args = split_arguments(arguments)
        .into_iter()
        .map(|argument| resolve_text(argument, callables, scope, visiting))
        .collect::<Vec<_>>();
    let result = evaluate_callable(name.trim(), &args, callables, scope, visiting);
    visiting.expressions.remove(expression);
    result
}

fn evaluate_callable(
    name: &str,
    args: &[String],
    callables: &[ParsedCallable],
    scope: &HashMap<String, String>,
    visiting: &mut Visiting,
) -> Option<String> {
    let mut matches = callables.iter().filter(|callable| {
        callable.metadata.name == name && callable.metadata.parameters.len() == args.len()
    });
    let callable = matches.next()?;
    visiting.calls_left = visiting.calls_left.checked_sub(1)?;
    if matches.next().is_some() || !visiting.callables.insert(callable.metadata.hash.clone()) {
        return None;
    }

    let mut env = visiting.globals.clone();
    // An argument without a value is a name of the caller, not the global one.
    let unknown = args.iter().filter(|arg| scope.get(*arg) == Some(*arg));
    env.extend(unknown.map(|arg| (arg.clone(), arg.clone())));
    for (parameter, value) in callable.metadata.parameters.iter().zip(args) {
        env.insert(parameter.name.clone(), value.clone());
    }
    let result = evaluate_statements(&callable.ast.statements, callables, &mut env, visiting);
    visiting.callables.remove(&callable.metadata.hash);
    result
}

fn evaluate_statements(
    statements: &[Stmt],
    callables: &[ParsedCallable],
    env: &mut HashMap<String, String>,
    visiting: &mut Visiting,
) -> Option<String> {
    for statement in statements {
        match statement {
            Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value } => {
                if let Some(value) = evaluate_expr(value, callables, env, visiting) {
                    env.insert(name.clone(), value);
                }
            }
            Stmt::Return(value) => return evaluate_expr(value, callables, env, visiting),
            _ => {}
        }
    }
    None
}

fn evaluate_expr(
    expression: &Expr,
    callables: &[ParsedCallable],
    env: &HashMap<String, String>,
    visiting: &mut Visiting,
) -> Option<String> {
    match expression {
        Expr::Literal(value) => Some(value.clone()),
        Expr::Var(name) => Some(resolve_text(name, callables, env, visiting)),
        Expr::Concat(left, right) => Some(joined_text(
            &evaluate_expr(left, callables, env, visiting)?,
            &evaluate_expr(right, callables, env, visiting)?,
        )),
        Expr::StructLiteral { .. } => None,
        Expr::Attr { object, field } => {
            let key = format!("{}.{}", expression_name(object)?, field);
            Some(resolve_text(&key, callables, env, visiting))
        }
        Expr::Call {
            name,
            receiver,
            args,
        } if name == "index" => {
            let collection = expression_name(receiver.as_deref()?)?;
            let key = evaluate_expr(args.first()?, callables, env, visiting)?;
            env.get(&format!("{collection}[{key}]")).cloned()
        }
        Expr::Call {
            name,
            receiver,
            args,
        } if name == "Sprintf" && expression_name(receiver.as_deref()?)? == "fmt" => {
            let format = evaluate_expr(args.first()?, callables, env, visiting)?;
            let values = args
                .iter()
                .skip(1)
                .map(|arg| evaluate_expr(arg, callables, env, visiting))
                .collect::<Option<Vec<_>>>()?;
            Some(apply_sprintf(&format, &values))
        }
        Expr::Call {
            name,
            receiver: None,
            args,
        } => {
            let values = args
                .iter()
                .map(|arg| evaluate_expr(arg, callables, env, visiting))
                .collect::<Option<Vec<_>>>()?;
            evaluate_callable(name, &values, callables, env, visiting)
        }
        Expr::Call { receiver, .. } => receiver
            .as_deref()
            .and_then(|receiver| evaluate_expr(receiver, callables, env, visiting)),
        Expr::Joined { vals } if vals.len() == 1 => {
            evaluate_expr(&vals[0], callables, env, visiting)
        }
        Expr::Empty | Expr::Joined { .. } => None,
    }
}

fn expression_name(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Var(name) => Some(name.clone()),
        Expr::StructLiteral { .. } => None,
        Expr::Attr { object, field } => Some(format!("{}.{}", expression_name(object)?, field)),
        _ => None,
    }
}

fn resolve_text(
    value: &str,
    callables: &[ParsedCallable],
    scope: &HashMap<String, String>,
    visiting: &mut Visiting,
) -> String {
    let resolved = evaluate_expression_text(value, scope);
    evaluate_call_text_inner(&resolved, callables, scope, visiting).unwrap_or(resolved)
}

fn split_arguments(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut quote = None;
    let mut start = 0usize;

    for (index, character) in input.char_indices() {
        match character {
            '"' | '`' if quote.is_none() => quote = Some(character),
            character if quote == Some(character) => quote = None,
            '(' | '[' | '{' if quote.is_none() => depth += 1,
            ')' | ']' | '}' if quote.is_none() => depth -= 1,
            ',' if quote.is_none() && depth == 0 => {
                parts.push(input[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    let tail = input[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{Package, evaluate_call_text};

    #[test]
    fn stops_on_call_text_that_reaches_itself_through_an_argument() {
        // DeathStarBench vendors mongo-driver, whose document builder does
        // `db.doc = AppendHeader(db.doc, bsontype.Array, key)` (issue #138).
        let call = "AppendHeader(db.doc, bsontype.Array, key)";
        let scope = HashMap::from([("db.doc".to_string(), call.to_string())]);

        let package = Package {
            callables: &[],
            globals: &scope,
        };
        assert_eq!(evaluate_call_text(call, package, &scope), None);
    }

    #[test]
    fn stops_on_call_text_that_grows_on_every_expansion() {
        // `x.y = wrap(x.y, 1)` and `v = wrap(x.y, 1)` keep producing new text,
        // so only the depth cap ends the expansion.
        let scope = HashMap::from([
            ("x.y".to_string(), "wrap(x.y, 1)".to_string()),
            ("v".to_string(), "wrap(wrap(x.y, 1), 1)".to_string()),
        ]);

        let package = Package {
            callables: &[],
            globals: &scope,
        };
        assert_eq!(evaluate_call_text("wrap(v, 1)", package, &scope), None);
    }

    #[test]
    fn too_many_calls_leave_the_text_unknown() {
        let fans = |depth: usize| {
            let next = |i| {
                format!(
                    "func h{}(t string) string {{ return h{i}(t) + h{i}(t) }}\n",
                    i + 1
                )
            };
            let helpers: String = (0..depth).map(next).collect();
            let code = format!(
                "package main\n\nimport \"net/http\"\n\nfunc h0(t string) string {{ return t }}\n{helpers}\
                 func add(t string) string {{ return t + \"/x\" }}\n\
                 func u() string {{ url := \"http://a\"; tag := h{depth}(url); url = add(url); return url }}\n\
                 func f() {{ http.Get(u()) }}\n"
            );
            let record = crate::extraction::extract_syntactic(&code, "p/0.go");
            let mut file = record.expect("Go source parses").into();
            crate::extraction::identify(&mut file);
            file.raw_restcalls[0].target_uri.clone()
        };
        assert_eq!(fans(3), "http://a/x");
        assert_eq!(fans(20), "u()");
    }

    #[test]
    fn text_of_another_function_has_no_names_of_its_caller() {
        let uris = |calls: &str| {
            let code = format!(
                "package main\n\nimport \"net/http\"\n\nconst base = \"http://a\"\n\n\
                 func u() string {{ return base }}\n\nfunc id(p string) string {{ return p }}\n\n\
                 func New() *C {{ return &C{{url: base}} }}\n\n{calls}\n"
            );
            let record = crate::extraction::extract_syntactic(&code, "p/0.go");
            let mut file = record.expect("Go source parses").into();
            crate::extraction::identify(&mut file);
            let calls = file.raw_restcalls.iter();
            calls.map(|c| c.target_uri.clone()).collect::<Vec<_>>()
        };
        let both = "http.Get(u()); http.Get(c.url)";
        let parameter = format!("func (c *C) f(base string) {{ {both} }}");
        assert_eq!(uris(&parameter), ["http://a", "http://a"]);
        let local = format!("func (c *C) f() {{ base := \"http://b\"; {both} }}");
        assert_eq!(uris(&local), ["http://a", "http://a"]);
        let argument = "func f(base string) { http.Get(id(base)) }";
        assert_eq!(uris(argument), ["base"]);
        let field = "func NewD(url string) *D { return &D{url: url} }\n\n\
                     func (d *D) f() { url := d.url + \"/b\"; http.Get(url) }";
        assert_eq!(uris(field), ["d.url/b"]);
    }
}
