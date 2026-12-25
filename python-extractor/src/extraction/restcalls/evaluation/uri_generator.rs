use std::collections::HashMap;

use models::{
    Callable, Import, Namespace, ParsedCallable, RestCall,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{
    callees::Callees,
    expr::{flatten_attr_to_dot_key, literals},
    python::{env_lookup::env_lookup_in, parser::parse_expression},
    strings::split_concat,
    symbolic::{AnalysisResult, is_none},
};

use super::{helper_calls::bind_url, text_calls::as_text_calls};
use crate::extraction::restcalls::identification::method_call::{
    is_call_without_path, is_dotted_name, is_text_without_path, url_argument,
};

type ResolvedPart = Vec<String>;

/// Upper bound on URIs generated for one call target (see #57).
const MAX_TARGET_URIS: usize = 256;

/// Resolves a URI template into every possible concrete URI.
///
/// The template is a Python string-concatenation expression (parts separated by `+`).
/// Each part is resolved against the symbolic `analysis_result` environment:
/// - Quoted string literals have their quotes stripped.
/// - Variables mapped to a single `Expr::Literal` produce one value.
/// - Variables mapped to `Expr::Joined` expand the result set.
/// - f-string literals are resolved by [`resolve_fstring`].
///
/// The resolved parts are combined via Cartesian product, so two parts with 2 and
/// 3 possible values respectively produce 6 URIs. At most `MAX_TARGET_URIS` (256) are
/// returned: the first ones in that combination order.
///
/// The value of [`URL`], if it is a path, counts instead of the template. A template that is
/// text without a path gives only the results that are a target.
pub fn generate_target_uris(
    template: &str,
    analysis_result: &AnalysisResult,
    enums_map: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let needs_path = is_text_without_path(template);
    // Like `d.get("key")`, unless a helper gives a path.
    let template = match has_path(analysis_result.final_env.get(URL)) {
        true => URL,
        false if is_call_without_path(template) => return vec![],
        false => template,
    };
    let resolved_parts: Vec<ResolvedPart> =
        get_resolved_parts(template, analysis_result, enums_map);

    let mut uris = combine(resolved_parts);
    if needs_path {
        uris.retain(|uri| is_target(uri));
    }
    let all = uris.clone();
    uris.retain(|uri| {
        // A known alternative counts alone, like the default of a lookup.
        let is_known = |other: &String| after_unknown_base(other).is_none();
        after_unknown_base(uri).is_none_or(|path| {
            let mut others = all.iter().filter(|other| is_known(other));
            !others.any(|other| other.ends_with(path))
        })
    });
    uris
}

/// What follows a base that is an environment variable without a known value:
/// `{os.environ["BASE"]}/x`.
fn after_unknown_base(uri: &str) -> Option<&str> {
    let address = uri.split_once("://").map_or(uri, |(_, address)| address);
    let (source, path) = address.strip_prefix('{')?.split_once('}')?;
    env_lookup_in(source).map(|_| path)
}

/// `template` with the names of a concatenation as holes: `self.base + path` ->
/// `{self.base} + {path}`. They get the same values, but one without a value stays a hole.
pub fn with_holes(template: &str) -> String {
    let is_name = |part: &str| {
        let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
        part.chars().all(is_part) && part.starts_with(|c: char| c.is_alphabetic() || c == '_')
    };
    let parts = split_concat(template)
        .into_iter()
        .map(|part| match is_name(part) {
            true => format!("{{{part}}}"),
            false => part.to_string(),
        });
    parts.collect::<Vec<_>>().join(" + ")
}

/// Name for the value of the URL argument; no Python name starts like this.
const URL: &str = "$url";

/// The URL of `call` if it has a call or a `%` in it. From the argument itself: the template has
/// lost quotes.
pub fn call_operands(
    call: &RestCall,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> Vec<(String, Expr)> {
    let is_function = |c: &&ParsedCallable| matches!(c.metadata.namespace, Namespace::Module(_));
    let callees = Callees {
        own: file.callables.iter().filter(is_function).collect(),
        files,
        reaches: &|object, callee| is_visible(object, &callee.metadata, file, files),
    };
    url_argument(&call.call_arguments)
        .filter(|raw| raw.contains(['(', '%']))
        .and_then(parse_expression)
        .map(|url| bind_url(&url, &call.function_hash, file, files))
        .map(|url| (URL.to_string(), callees.resolve(&as_text_calls(url))))
        .into_iter()
        .collect()
}

/// Is `callee` a method of the class `object`, or imported here, itself or with its module
/// `object`?
fn is_visible(
    object: Option<&Expr>,
    callee: &Callable,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> bool {
    let name = match object {
        None => callee
            .name
            .split('(')
            .next()
            .unwrap_or_default()
            .trim()
            .to_string(),
        // `bind_url` binds those that are sure.
        Some(Expr::Var(name)) if name == "self" || name == "cls" => return false,
        Some(Expr::Var(name)) => name.clone(),
        Some(Expr::Attr { object, field }) => flatten_attr_to_dot_key(object, field),
        Some(_) => return false,
    };
    if callee.file_path == file.file_path {
        return matches!(&callee.namespace, Namespace::Class(class) if *class == name);
    }
    // Services can have modules of the same name: the nearest one counts.
    let nearness = |path: &str| {
        let pairs = path.split('/').zip(file.file_path.split('/'));
        pairs.take_while(|(a, b)| a == b).count()
    };
    let is_from = |import: &Import| {
        let module = import.orig_module.trim_matches('.').replace('.', "/");
        let module = match object.is_some() && !import.orig_name.is_empty() {
            true => format!("{module}/{}", import.orig_name),
            false => module,
        };
        let end = format!("/{}.py", module.trim_matches('/'));
        let paths = files.iter().map(|f| f.file_path.as_str());
        let named = paths.filter(|path| format!("/{path}").ends_with(&end));
        named.max_by_key(|path| nearness(path)) == Some(callee.file_path.as_str())
    };
    let mut imports = file.imports.iter();
    imports.any(|import| import.codeword == name && is_from(import))
}

/// `cache.get(key(n))` is no HTTP call.
fn has_path(bound: Option<&(Option<String>, Expr)>) -> bool {
    bound.is_some_and(|(_, value)| {
        let texts = literals(std::slice::from_ref(value));
        let mut texts = texts.iter();
        texts.any(|text| {
            let is_open = text.starts_with('{') && text.contains('/');
            text.contains("://") || text.starts_with('/') || is_open
        })
    })
}

/// `http://beta/x`, `/x`, or `/x` after an unknown base: `{base}/x`, `os.environ["BASE"]/x`. Not
/// `key:http://beta/x`, and not `http://beta{path}`, which has no known path.
fn is_target(uri: &str) -> bool {
    let has_holes = uri.contains(['{', '}']);
    let is_known = |path: &str| {
        let mut texts = path.split(['{', '}']).step_by(2);
        texts.any(|text| text.contains(char::is_alphanumeric))
    };
    path_of(uri).is_some_and(|path| !has_holes || is_known(path))
}

/// The path of a URL or after an unknown base, `None` for other text.
fn path_of(uri: &str) -> Option<&str> {
    let mut rest = uri;
    while let Some((_, after)) = rest.strip_prefix('{').and_then(|hole| hole.split_once('}')) {
        rest = after;
    }
    if rest.starts_with('/') {
        return Some(rest);
    }
    let schemes = [rest.strip_prefix("://"), uri.strip_prefix("http://")];
    let schemes = schemes.into_iter().chain([uri.strip_prefix("https://")]);
    if let Some(address) = schemes.flatten().next() {
        return Some(address.split_once('/').map_or("", |(_, path)| path));
    }
    // The value of a constant can be source text: `os.getenv("BASE", "http://beta")`.
    let (base, path) = uri.split_once(")/").or_else(|| uri.split_once("]/"))?;
    is_dotted_name(base.split(['(', '[']).next()?).then_some(path)
}

/// Each text that has one value of every part.
fn combine(parts: Vec<ResolvedPart>) -> Vec<String> {
    parts.into_iter().fold(vec!["".to_string()], |acc, parts| {
        acc.iter()
            .flat_map(|base| parts.iter().map(move |part| format!("{base}{part}")))
            .take(MAX_TARGET_URIS)
            .collect()
    })
}

fn get_resolved_parts(
    template: &str,
    analysis_result: &AnalysisResult,
    enums_map: &HashMap<String, Vec<String>>,
) -> Vec<ResolvedPart> {
    let mut all_parts = Vec::new();
    let mut unknown = Vec::new();

    for part in template.split('+') {
        let part = part.trim();
        // A whole-part `{name}` hole looks up `name`.
        let lookup_key = part
            .strip_prefix('{')
            .and_then(|hole| hole.strip_suffix('}'))
            .filter(|name| !name.contains(['{', '}']))
            .unwrap_or(part)
            .trim_end_matches(".value");
        let expr = value_of(lookup_key, analysis_result);
        // In `url = "%s/x" % url` the name in the value is the one before, which has no value.
        let earlier = format!("{{{lookup_key}}}");
        let without_itself = |text: &str| text.replace(&earlier, &format!("{{{earlier}}}"));

        if part.len() >= 2 && part.starts_with('"') && part.ends_with('"') {
            all_parts.push(vec![part[1..part.len() - 1].to_string()]);
            continue;
        }

        match expr {
            Some((_, Expr::Literal(s))) => {
                if s.contains('{') || s.starts_with("f\"") || s.starts_with("f'") {
                    all_parts.extend(resolve_fstring(
                        &without_itself(s),
                        analysis_result,
                        enums_map,
                    ));
                } else {
                    all_parts.push(vec![s.clone()]);
                }
            }
            Some((_, Expr::Joined { vals })) => {
                let known = literals(vals);
                all_parts.push(if known.is_empty() {
                    vec![part.to_string()]
                } else {
                    let texts = known.iter().flat_map(|text| match text.contains('{') {
                        true => {
                            let text = without_itself(text);
                            combine(resolve_fstring(&text, analysis_result, enums_map))
                        }
                        false => vec![text.clone()],
                    });
                    texts.take(MAX_TARGET_URIS).collect()
                });
            }

            // Used when the target URL is directly an f-string
            _ if part.contains('{') => {
                all_parts.extend(resolve_fstring(part, analysis_result, enums_map));
            }
            _ => {
                let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
                if part.chars().all(is_name) {
                    unknown.push(all_parts.len());
                }
                all_parts.push(vec![part.to_string()]);
            }
        }
    }
    mark_names_in_host(&mut all_parts, &unknown);
    all_parts
}

/// `None` is no text, so a name with that value has none that is known.
fn value_of<'r>(name: &str, analysis: &'r AnalysisResult) -> Option<&'r (Option<String>, Expr)> {
    let value = analysis.final_env.get(name);
    value.filter(|(_, value)| !is_none(value))
}

/// Writes the names without a value, at `unknown`, as `{name}` in a host with a dot:
/// `"http://" + env + ".example.com"` is not the host `env.example.com`.
fn mark_names_in_host(parts: &mut [ResolvedPart], unknown: &[usize]) {
    let first = |part: &ResolvedPart| part.first().cloned().unwrap_or_default();
    let uri: String = parts.iter().map(first).collect();
    let Some(start) = uri.find("://").map(|at| at + 3) else {
        return;
    };
    let host = uri[start..].split(['/', '?', '#', ':']).next();
    let Some(host) = host.filter(|host| host.contains('.')) else {
        return;
    };
    let mut at = 0;
    for (index, part) in parts.iter_mut().enumerate() {
        let text = first(part);
        if unknown.contains(&index) && (start..start + host.len()).contains(&at) {
            *part = vec![format!("{{{text}}}")];
        }
        at += text.len();
    }
}

/// Parses a Python f-string character-by-character and resolves it into a list
/// of `ResolvedPart`s (one per segment).
///
/// Literal text segments become single-element `Vec`s. `{var}` placeholders are
/// resolved against `analysis_result`:
/// - `Expr::Literal` -> single value
/// - `Expr::Joined` -> multiple values (expands the Cartesian product)
/// - `Expr::Var` with a known enum dtype -> all enum variants from `enums_map`
/// - Anything else -> the placeholder text unchanged (`{var}`)
///
/// Escaped braces (`{{` / `}}`) are treated as literal `{` / `}`.
fn resolve_fstring(
    string_literal: &str,
    analysis_result: &AnalysisResult,
    enums_map: &HashMap<String, Vec<String>>,
) -> Vec<ResolvedPart> {
    let mut resolved_parts = Vec::new();
    let mut current_literal = String::new();

    // `f` is a prefix only before a quote: `foo/{id}` keeps it.
    let content = string_literal
        .strip_prefix('f')
        .filter(|rest| rest.starts_with(['"', '\'']))
        .unwrap_or(string_literal)
        .trim_matches(|c| c == '"' || c == '\'');

    let mut chars = content.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '{' => {
                if chars.peek() == Some(&'{') {
                    current_literal.push(chars.next().unwrap());
                    continue;
                }
                if !current_literal.is_empty() {
                    resolved_parts.push(vec![current_literal.clone()]);
                    current_literal.clear();
                }

                let mut expr_str = String::new();
                while let Some(&next_c) = chars.peek() {
                    if next_c == '}' {
                        chars.next();
                        break;
                    }
                    expr_str.push(chars.next().unwrap());
                }

                let var_name = expr_str.trim().trim_end_matches(".value");
                let resolved = match value_of(var_name, analysis_result) {
                    Some((_, Expr::Literal(s))) => vec![s.clone()],
                    Some((_, Expr::Joined { vals })) if !literals(vals).is_empty() => {
                        literals(vals)
                    }
                    Some((dtype, Expr::Var(_))) => dtype
                        .as_deref()
                        .and_then(|t| enums_map.get(t))
                        .cloned()
                        .unwrap_or_else(|| vec![format!("{{{}}}", var_name)]),
                    _ => vec![
                        env_lookup_in(var_name)
                            .and_then(|lookup| lookup.value(&analysis_result.final_env))
                            .unwrap_or_else(|| format!("{{{}}}", var_name)),
                    ],
                };
                resolved_parts.push(resolved);
            }
            '}' => {
                if chars.peek() == Some(&'}') {
                    current_literal.push(chars.next().unwrap());
                } else {
                    current_literal.push(c);
                }
            }
            _ => current_literal.push(c),
        }
    }

    if !current_literal.is_empty() {
        resolved_parts.push(vec![current_literal]);
    }
    resolved_parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_result() -> AnalysisResult {
        AnalysisResult {
            return_value: Expr::Literal(String::new()),
            final_env: HashMap::new(),
        }
    }

    #[test]
    fn lone_quote_part_does_not_panic() {
        // `"a+" + x` splits on `+` into `"a`, `"` and `x`; the lone `"` used to panic.
        let uris = generate_target_uris("\"a+\" + x", &empty_result(), &HashMap::new());
        assert_eq!(uris, vec!["\"a\"x".to_string()]);
    }

    #[test]
    fn unknown_name_in_a_dotted_host_is_a_hole() {
        let mut env = empty_result();
        joined(&mut env, "PATH", &["/items"]);
        joined(&mut env, "known", &["prod"]);
        for (template, expected) in [
            (
                r#""http://" + env + ".example.com" + PATH"#,
                "http://{env}.example.com/items",
            ),
            (
                r#""http://" + beta.addr + PATH"#,
                "http://{beta.addr}/items",
            ),
            (
                r#""http://" + known + ".example.com" + PATH"#,
                "http://prod.example.com/items",
            ),
            (
                r#""http://api.example.com/" + id"#,
                "http://api.example.com/id",
            ),
            (r#""http://" + host + PATH"#, "http://host/items"),
            (r#"base + PATH"#, "base/items"),
            // The outer quotes are gone if the chain starts and ends with a literal.
            (
                r#"http://" + env + ".example.com/items"#,
                r#"http://"{env}".example.com/items"#,
            ),
        ] {
            let uris = generate_target_uris(template, &env, &HashMap::new());
            assert_eq!(uris, vec![expected.to_string()], "{template}");
        }
    }

    #[test]
    fn empty_literal_part_resolves_to_empty_string() {
        let uris = generate_target_uris("\"\" + \"/api\"", &empty_result(), &HashMap::new());
        assert_eq!(uris, vec!["/api".to_string()]);
    }

    fn joined(env: &mut AnalysisResult, name: &str, vals: &[&str]) {
        let vals = vals.iter().map(|v| Expr::Literal(v.to_string())).collect();
        env.final_env
            .insert(name.to_string(), (None, Expr::Joined { vals }));
    }

    #[test]
    fn expansion_is_capped_deterministically() {
        let mut env = empty_result();
        let names: Vec<String> = (0..20).map(|i| format!("v{i}")).collect();
        for name in &names {
            joined(&mut env, name, &["a", "b"]);
        }
        let uris = generate_target_uris(&names.join(" + "), &env, &HashMap::new());
        assert_eq!(uris.len(), MAX_TARGET_URIS);
        assert_eq!(uris[0], "a".repeat(20));
        assert_eq!(uris[1], "a".repeat(19) + "b");
        assert_eq!(uris[255], "a".repeat(12) + &"b".repeat(8));
    }

    #[test]
    fn leading_f_of_plain_value_is_kept() {
        let mut env = empty_result();
        env.final_env.insert(
            "HOST".to_string(),
            (None, Expr::Literal("frontend/{x}".to_string())),
        );
        let uris = generate_target_uris("HOST + \"/y\"", &env, &HashMap::new());
        assert_eq!(uris, vec!["frontend/{x}/y"]);
    }

    #[test]
    fn fstring_prefix_is_stripped() {
        let uris = generate_target_uris("f\"frontend/{id}\"", &empty_result(), &HashMap::new());
        assert_eq!(uris, vec!["frontend/{id}"]);
    }

    #[test]
    fn cleaned_target_starting_with_f_is_kept() {
        // `requests.get(f"files/{id}")` reaches evaluation already unquoted.
        let uris = generate_target_uris("files/{id}", &empty_result(), &HashMap::new());
        assert_eq!(uris, vec!["files/{id}"]);
    }

    #[test]
    fn small_expansion_is_unchanged() {
        let mut env = empty_result();
        joined(&mut env, "x", &["a", "b"]);
        joined(&mut env, "y", &["1", "2", "3"]);
        let uris = generate_target_uris("x + y", &env, &HashMap::new());
        assert_eq!(uris, vec!["a1", "a2", "a3", "b1", "b2", "b3"]);
    }
}
