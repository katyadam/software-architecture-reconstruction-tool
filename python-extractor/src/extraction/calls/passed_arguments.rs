use models::{CallStatement, Callable, Namespace, Parameter};

use statix::strings::literal_source;

/// The parameters of `callee` that `call` passes, with the source text of each value: a
/// literal without its prefix, empty for an empty one. `None` for a call with `*args` or `**options`: they can fill any parameter.
pub(crate) fn passed_arguments(
    callee: &Callable,
    call: &CallStatement,
) -> Option<Vec<(String, String)>> {
    // The parameters are split at each comma, also at one in a string.
    let is_name = |p: &Parameter| {
        let name = p.name.trim_start_matches('*');
        name == "/" || name.chars().all(|c| c.is_alphanumeric() || c == '_')
    };
    if call.arguments.iter().any(|a| a.value.starts_with('*'))
        || !callee.parameters.iter().all(is_name)
    {
        return None;
    }
    // A method is called on its object, or on its class with the object as an argument.
    let receiver = call.function_name.rsplit('.').nth(1);
    let bound = |name: &str| match &callee.namespace {
        Namespace::Class(class) => name == "cls" || name == "self" && receiver != Some(class),
        Namespace::Module(_) => false,
    };
    let names = callee.parameters.iter().map(|p| p.name.as_str());
    let mut positional = names
        .filter(|name| !bound(name) && *name != "/")
        .take_while(|name| !name.starts_with('*'));
    let passed = call.arguments.iter().filter_map(|argument| {
        let name = match argument.assigned_variable.as_str() {
            "" => positional.next()?,
            name => name,
        };
        let source = argument.value.trim();
        let body = source.trim_start_matches(['r', 'b', 'u', 'R', 'B', 'U']);
        let source = literal_source(body).unwrap_or_else(|| source.to_string());
        Some((name.to_string(), source))
    });
    Some(passed.collect())
}

#[cfg(test)]
mod tests {
    use statix::util::get_python_tree;

    use super::*;
    use crate::extraction::{
        callables::extractor::CallablesExtractor,
        calls::extractor::CallsExtractor,
        extractor::{ExtractParams, Extractor},
    };

    /// `name=value` of each argument that the only call in `code` passes to the only function.
    fn passed(code: &str) -> Option<Vec<String>> {
        let tree = get_python_tree(code);
        let params = || ExtractParams::new(&tree, code);
        let callee = CallablesExtractor.extract(params()).remove(0);
        let call = CallsExtractor.extract(params()).remove(0).call_statement;
        let passed = passed_arguments(&callee, &call)?;
        Some(passed.iter().map(|(n, v)| format!("{n}={v}")).collect())
    }

    #[test]
    fn arguments_by_position_and_name() {
        for (code, expected) in [
            ("def f(a, b=1): pass\nf(x, 'y')", &["a=x", "b='y'"] as &[_]),
            ("def f(a, b=1): pass\nf(b=y, a=x)", &["b=y", "a=x"]),
            ("def f(a, /, b): pass\nf(x, y)", &["a=x", "b=y"]),
            (
                "def f(\n    a,  # first\n    b=1,\n): pass\nf(x, y)",
                &["a=x", "b=y"],
            ),
            (
                "def f(a, b=1): pass\nf(x or '', r'y')",
                &["a=x or ''", "b='y'"],
            ),
            ("def f(a, *rest, b=1): pass\nf(x, y, b=z)", &["a=x", "b=z"]),
            ("class C:\n    def f(self, a): pass\no.f(x)", &["a=x"]),
            (
                "class C:\n    @staticmethod\n    def f(a): pass\nC.f(x)",
                &["a=x"],
            ),
            (
                "class C:\n    def f(self, a): pass\nC.f(o, x)",
                &["self=o", "a=x"],
            ),
        ] {
            assert_eq!(passed(code).unwrap(), expected, "{code}");
        }
        assert_eq!(passed("def f(a, s=',', b=1): pass\nf(x, y, z)"), None);
        assert_eq!(passed("def f(a, b=1): pass\nf(x, *y)"), None);
        assert_eq!(passed("def f(a, b=1): pass\nf(x, **y)"), None);
    }
}
