use std::str::FromStr;

use models::{Argument, CallStatement, HttpMethod, RestCall};
use statix::{python::env_lookup::env_lookup_in, strings::unquote};

use crate::extraction::restcalls::identification::{
    HTTP_METHODS, request, strategy::IdentificationStrategy,
};

const QUOTES: [char; 2] = ['"', '\''];

#[derive(Default)]
pub struct MethodCallIdentificationStrategy {}

impl MethodCallIdentificationStrategy {
    pub fn new() -> Self {
        Self {}
    }

    fn identify_http_method(&self, function_name: &str) -> Option<HttpMethod> {
        if let Some(last) = function_name.split(".").last() {
            HTTP_METHODS
                .iter()
                .find(|m| last.to_ascii_lowercase() == **m)
                .and_then(|m| HttpMethod::from_str(m).ok())
        } else {
            None
        }
    }
}

/// The argument of `call` that has the URL.
pub(crate) fn url_argument(call: &RestCall) -> Option<&str> {
    let arguments = &call.call_arguments;
    let at = request::starts_with_method(arguments, call.http_method);
    url_at(arguments, usize::from(at))
}

/// `url=`, else the argument at this position.
pub(super) fn url_at(arguments: &[Argument], position: usize) -> Option<&str> {
    let url = request::named(arguments, "url").or_else(|| arguments.get(position));
    Some(&url?.value)
}

/// `url("items")` or `"{}{}".format(BASE, path)`: only their value can be a URI.
pub(crate) fn is_call_without_path(raw: &str) -> bool {
    let callee = raw.split_once('(').map(|(callee, _)| callee);
    let is_call = callee.is_some_and(is_dotted_name) && raw.ends_with(')');
    (is_call || is_formatted_literal(raw) || raw.contains(['{', '}']) && is_element(raw))
        && raw.contains(QUOTES)
        && !raw.contains('/')
}

/// `s["url"]`, also as a hole; not a lookup, which is known by its name.
fn is_element(raw: &str) -> bool {
    let raw = raw.trim_matches(['{', '}']);
    let parts = raw.strip_suffix(']').and_then(|raw| raw.split_once('['));
    parts.is_some_and(|(name, key)| is_dotted_name(name) && unquote(key).is_some())
        && env_lookup_in(raw).is_none()
}

/// `"..".format(..)` or `".." % ..`.
fn is_formatted_literal(raw: &str) -> bool {
    leading_literal(raw).is_some_and(|(_, _, after)| {
        let after = after.trim_start();
        after.starts_with('%') || after.starts_with(".format(")
    })
}

/// Names and quoted text without a `/`, as in `f"{BASE}{path}"`: only values can make a URI of it.
pub(crate) fn is_text_without_path(template: &str) -> bool {
    let mut operands = template.split('+').map(str::trim);
    !template.contains('/') && operands.any(|operand| leading_literal(operand).is_some())
}

/// Is an operand of the `+` in `raw` a call, as in `find(n) + "items"`?
fn has_call(raw: &str) -> bool {
    let mut operands = raw.split('+').map(str::trim);
    operands.any(|operand| {
        let callee = operand.strip_suffix(')').and_then(|o| o.split_once('('));
        callee.is_some_and(|(callee, _)| is_dotted_name(callee))
    })
}

/// Target of an HTTP call with `raw` as its URL. `None` for text that cannot be a URI.
pub(super) fn target_uri(raw: &str) -> Option<String> {
    if env_lookup_in(raw).is_some() {
        return Some(format!("{{{raw}}}"));
    }
    let element = is_element(raw).then(|| format!("{{{raw}}}"));
    if let Some(target) = element.or_else(|| concat_target(raw)) {
        return Some(target);
    }
    if is_call_without_path(raw) || is_text_without_path(raw) && has_call(raw) {
        return Some(raw.to_string());
    }
    let uri = statix::strings::clean_python_string(raw);
    let is_string_literal = raw.contains('"') || raw.contains('\'');
    // String literals with no `/` are not URIs (e.g. dict key lookups like `.get("key")`).
    // Bare variable names (no quotes) are passed through — evaluation resolves them later.
    if is_string_literal && !uri.contains('/') {
        return None;
    }
    Some(uri)
}

/// Inline `BASE + "/x"` as the template pass 3 evaluates, names as `{BASE}` holes.
/// Without a `/` also `f"{BASE}{path}"`, see [`is_text_without_path`].
/// `None`: other form, take the plain path.
fn concat_target(raw: &str) -> Option<String> {
    // Pass 3 splits on every `+`, so a `+` in quoted text cannot survive it.
    let mut rest = raw;
    while let Some(start) = rest.find(QUOTES) {
        let (content, after) = take_quoted(&rest[start..])?;
        if content.contains('+') {
            return None;
        }
        rest = after;
    }

    // No bracket tracking: a `+` inside brackets leaves fragments that fail below.
    let operands: Vec<&str> = raw.split('+').map(str::trim).collect();
    let is_plain = operands.len() < 2 || leading_literal(operands[0]).is_some();
    if raw.contains('/') && is_plain {
        return None;
    }

    let mut has_path = false;
    let template = operands
        .iter()
        .map(|operand| match leading_literal(operand) {
            Some((prefix, content, "")) => {
                has_path |= content.contains('/');
                let is_fstring = prefix.contains(['f', 'F']) && content.contains('{');
                Some(format!(
                    "{}\"{content}\"",
                    if is_fstring { "f" } else { "" }
                ))
            }
            Some(_) => None,
            None => (is_dotted_name(operand) || env_lookup_in(operand).is_some())
                .then(|| format!("{{{operand}}}")),
        })
        .collect::<Option<Vec<_>>>()?
        .join(" + ");
    let has_names = template.contains('{');
    (has_path || has_names && is_text_without_path(&template)).then_some(template)
}

/// `BASE`, `self.base`, `a.b.c`.
pub(crate) fn is_dotted_name(text: &str) -> bool {
    text.split('.').all(|name| {
        let mut chars = name.chars();
        chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
            && chars.all(|c| c.is_alphanumeric() || c == '_')
    })
}

/// `(prefix, content, remainder)` when `operand` starts with a string literal.
fn leading_literal(operand: &str) -> Option<(&str, &str, &str)> {
    let (prefix, quoted) = operand.split_at(operand.find(QUOTES)?);
    if prefix.len() > 2 || !prefix.chars().all(|c| "rRbBfFuU".contains(c)) {
        return None;
    }
    let (content, after) = take_quoted(quoted)?;
    Some((prefix, content, after))
}

/// `(content, remainder)` of text starting at a quote. `None` when unterminated.
fn take_quoted(text: &str) -> Option<(&str, &str)> {
    let quote = ["\"\"\"", "'''", "\"", "'"]
        .into_iter()
        .find(|q| text.starts_with(q))?;
    let body = &text[quote.len()..];
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if body[i..].starts_with(quote) {
            return Some((&body[..i], &body[i + quote.len()..]));
        }
    }
    None
}

impl IdentificationStrategy for MethodCallIdentificationStrategy {
    // The function_name ends with an HTTP method, or an argument has the method.
    fn identify_restcall(&self, call: &CallStatement, file_path: &str) -> Option<RestCall> {
        let (http_method, url) = match self.identify_http_method(&call.function_name) {
            Some(method) => (method, url_at(&call.arguments, 0)?),
            None => request::method_and_url(call)?,
        };
        let target_uri = target_uri(url)?;
        // FastAPI uses @app.<method> to declare an endpoint — not an outbound call.
        if call.is_decorator {
            return None;
        }
        if call.enclosing_function_name.is_none() && call.enclosing_class_name.is_none() {
            return None;
        }
        // Calls in a class body are not evaluated.
        let needs_values = is_call_without_path(&target_uri) || is_text_without_path(&target_uri);
        if call.enclosing_function_name.is_none() && needs_values {
            return None;
        }
        Some(RestCall {
            function_name: call.enclosing_function_name.clone().unwrap_or_default(),
            function_hash: call.enclosing_function_hash.clone().unwrap_or_default(),
            call_arguments: call.arguments.clone(),
            http_method,
            target_uri,
            file_path: file_path.to_string(),
            source_span: call.source_span.clone(),
            uri_parts: vec![],
        })
    }
}
