//! `client.request(method, url)`: the method is an argument, not the name of the function.

use models::{Argument, CallStatement, HttpMethod};
use statix::strings::unquote;

const FUNCTIONS: [&str; 2] = ["request", "stream"];

/// The method and the URL of `call`. The method is `Unknown` if only its value tells it.
pub(super) fn method_and_url(call: &CallStatement) -> Option<(HttpMethod, &str)> {
    let name = call.function_name.rsplit('.').next()?;
    if !FUNCTIONS.contains(&name) {
        return None;
    }
    let method = match unquote(method_argument(&call.arguments)?) {
        Some(text) => text.parse().ok()?,
        // Calls in a class body are not evaluated.
        None if call.enclosing_function_name.is_none() => return None,
        None => HttpMethod::Unknown,
    };
    let at = usize::from(starts_with_method(&call.arguments, method));
    let positional = || call.arguments.get(at).filter(is_positional);
    let url = named(&call.arguments, "url").or_else(positional)?;
    Some((method, &url.value))
}

pub(crate) fn method_argument(arguments: &[Argument]) -> Option<&str> {
    let first = || arguments.first().filter(is_positional);
    Some(&named(arguments, "method").or_else(first)?.value)
}

/// Is the first of `arguments`, those of a REST call with this method, the method? The URL of
/// another call is never the name of a method.
pub(super) fn starts_with_method(arguments: &[Argument], method: HttpMethod) -> bool {
    let is_method = |text: &str| text.parse::<HttpMethod>().is_ok();
    let first = arguments.first().filter(is_positional);
    let is_named = named(arguments, "method").is_some();
    first.is_some_and(|first| {
        let is_unknown = method == HttpMethod::Unknown && !is_named;
        is_unknown || unquote(&first.value).is_some_and(is_method)
    })
}

pub(super) fn named<'a>(arguments: &'a [Argument], name: &str) -> Option<&'a Argument> {
    arguments.iter().find(|arg| arg.assigned_variable == name)
}

/// Not `*args` or `**kwargs`.
fn is_positional(argument: &&Argument) -> bool {
    argument.assigned_variable.is_empty() && !argument.value.starts_with('*')
}
