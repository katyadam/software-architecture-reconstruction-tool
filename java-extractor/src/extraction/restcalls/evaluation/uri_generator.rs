use std::collections::HashSet;

use models::ir::ast::Expr;
use statix::{
    expr::{self, CONCAT_CALL},
    java::matcher::simple_name,
    java::parser::{parse_expression, without_wrappers},
    strings::{is_number, split_concat},
    symbolic::AnalysisResult,
};

use super::base_urls::{BASE, is_known, join};
use crate::extraction::endpoints::annotations::is_string_literal;

/// Every value one operand can have.
type ResolvedPart = Vec<String>;

/// Upper bound on URIs generated for one call target.
const MAX_TARGET_URIS: usize = 256;

/// Resolves a URI template string into every possible concrete URI.
///
/// The template is a Java string-concatenation expression (parts separated by `+`).
/// Each part is looked up in the symbolic `analysis_result` environment:
/// - String literals have their quotes stripped.
/// - Variables resolve to their value; one with several (`Expr::Joined`) expands the
///   result set, and an unknown operand inside it becomes a `{hole}`.
/// - `String.format` is a concatenation of its text and arguments; a choice has both values.
/// - Character literals, parentheses and casts have the value of what is in them.
/// - A base url stands in front of the path that it is for, see [`join`].
///
/// The resolved parts are combined via Cartesian product, so a template with two
/// `Joined` parts of sizes 2 and 3 produces 6 URIs, at most `MAX_TARGET_URIS`.
pub fn generate_target_uris(template: &str, analysis_result: &AnalysisResult) -> Vec<String> {
    let values = |template: &str| {
        let parts = split_concat(template);
        combine(parts.iter().map(|part| resolve_part(part, analysis_result)))
    };
    let (base, path) = template.split_once(BASE).unwrap_or(("\"\"", template));
    let (mut bases, paths) = (values(base), values(path));
    let is_sure = bases.iter().any(|base| is_known(base));
    bases.retain(|base| !is_sure || is_known(base));
    let bases = bases.iter();
    let joined = bases.flat_map(|b| paths.iter().map(move |p| join(b, p)));
    let mut seen = HashSet::new();
    let known = joined.filter(|uri| seen.insert(uri.clone()));
    let mut uris = known.take(MAX_TARGET_URIS).collect();
    drop_unknown_hosts(&mut uris);
    uris
}

/// The query does not decide on the endpoint. A `?` inside a hole starts none.
fn without_query(uri: &str) -> &str {
    let is_outside = |text: &str| text.matches('{').count() == text.matches('}').count();
    let mut marks = uri.match_indices('?').map(|(at, _)| &uri[..at]);
    marks.find(|before| is_outside(before)).unwrap_or(uri)
}

/// Without its host, a URI says nothing that one with a host and the same path does not.
fn drop_unknown_hosts(uris: &mut Vec<String>) {
    let known: HashSet<String> = uris
        .iter()
        .filter(|uri| uri.contains("://"))
        .map(|uri| host_and_path(uri))
        .filter(|(host, _)| !host.contains('{') && !is_loopback(host))
        .map(|(_, path)| path.to_string())
        .collect();
    uris.retain(|uri| {
        let (host, path) = host_and_path(uri);
        !host.contains('{') || !known.contains(path)
    });
}

/// `http://shop:80/a/b` -> `shop`, `a/b`; `{base}/a` -> `{base}`, `a`.
pub(super) fn host_and_path(uri: &str) -> (&str, &str) {
    let rest = uri.split_once("://").map_or(uri, |(_, rest)| rest);
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    (authority.split(':').next().unwrap_or(authority), path)
}

/// The host of a local run says nothing about the deployed one.
pub(super) fn is_loopback(host: &str) -> bool {
    host == "localhost" || host.starts_with("127.")
}

/// [["a"], ["ba", "ab"], ["c"]] -> ["abac", "aabc"]; of those that differ only in the query, the
/// first one.
fn combine(parts: impl IntoIterator<Item = ResolvedPart>) -> Vec<String> {
    parts.into_iter().fold(vec![String::new()], |acc, values| {
        let mut seen = HashSet::new();
        acc.iter()
            .flat_map(|base| values.iter().map(move |value| format!("{base}{value}")))
            .filter(|uri| seen.insert(without_query(uri).to_string()))
            .take(MAX_TARGET_URIS)
            .collect()
    })
}

fn resolve_part(part: &str, analysis: &AnalysisResult) -> ResolvedPart {
    // If it's a literal quote "value", strip the quotes
    if part.len() >= 2 && part.starts_with('"') && part.ends_with('"') {
        return vec![part[1..part.len() - 1].to_string()];
    }
    if analysis.final_env.contains_key(part) {
        return resolve_name(part, analysis);
    }
    if let Some(inner) = without_wrappers(part) {
        let operands = split_concat(&inner);
        // Else it can be a sum: `(id + 1)`.
        if operands.len() == 1 || operands.iter().take(2).any(|o| is_text(o, analysis)) {
            return combine(operands.iter().map(|o| resolve_part(o, analysis)));
        }
    } else if let Some(name) = part.strip_suffix(".toString()")
        && let Some((Some(datatype), _)) = analysis.final_env.get(name)
        && matches!(simple_name(datatype), "String" | "URI" | "URL")
    {
        return resolve_name(name, analysis);
    } else if let Some(text) = text_of(part) {
        return resolve_expr(&text, analysis);
    } else if part.starts_with('\'')
        && let Some(Expr::Literal(character)) = parse_expression(part)
    {
        return vec![character];
    }
    resolve_name(part, analysis)
}

/// The texts that `String.format(..)`, `String.valueOf(..)` or `(a ? b : c)` consists of.
fn text_of(part: &str) -> Option<Expr> {
    let expr = part.ends_with([')', '}']).then(|| parse_expression(part))?;
    expr.filter(expr::is_text)
}

/// Is `operand` surely a `String`? A number that a caller passes only has that type here.
fn is_text(operand: &str, analysis: &AnalysisResult) -> bool {
    let known = analysis.final_env.get(operand);
    is_string_literal(operand)
        || text_of(operand).is_some_and(|text| !matches!(text, Expr::Joined { .. }))
        || known.is_some_and(|(datatype, value)| {
            datatype.as_deref() == Some("String") && !values_of(value).iter().all(|v| is_number(v))
        })
        || without_wrappers(operand).is_some_and(|inner| {
            let mut operands = split_concat(&inner).into_iter().take(2);
            operands.any(|o| is_text(o, analysis))
        })
}

/// Values of an expression that is not evaluated yet.
fn resolve_expr(expr: &Expr, analysis: &AnalysisResult) -> ResolvedPart {
    match expr {
        Expr::Var(name) => resolve_name(name, analysis),
        Expr::Concat(left, right) => {
            combine([left, right].map(|side| resolve_expr(side, analysis)))
        }
        Expr::Call { name, args, .. } if name == CONCAT_CALL => {
            combine(args.iter().map(|arg| resolve_expr(arg, analysis)))
        }
        Expr::Joined { vals } => {
            let texts = vals.iter().flat_map(|side| resolve_expr(side, analysis));
            texts.take(MAX_TARGET_URIS).collect()
        }
        other => values_of(other),
    }
}

/// Values bound to `name`; without any, a typed hole like in Python.
fn resolve_name(name: &str, analysis: &AnalysisResult) -> ResolvedPart {
    match analysis.final_env.get(name) {
        Some((_, value)) if has_text(value) => values_of(value),
        _ => vec![format!("{{{name}}}")],
    }
}

fn has_text(value: &Expr) -> bool {
    match value {
        Expr::Literal(_) | Expr::Concat(..) => true,
        Expr::Joined { vals } => vals.iter().any(has_text),
        _ => false,
    }
}

fn values_of(value: &Expr) -> ResolvedPart {
    match value {
        Expr::Literal(text) => vec![text.clone()],
        Expr::Concat(left, right) => combine([values_of(left), values_of(right)]),
        // A branch that leaves the variable unknown gives no value, unless all do.
        Expr::Joined { vals } if vals.iter().any(has_text) => vals
            .iter()
            .filter(|v| has_text(v))
            .flat_map(values_of)
            .take(MAX_TARGET_URIS)
            .collect(),
        Expr::Var(name) => vec![format!("{{{name}}}")],
        _ => vec!["{value}".to_string()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mirrors the pass3 Err-branch path: no method env is available (default
    /// analysis), but a fully-literal URL must still resolve with its quotes
    /// stripped -- not survive as a quoted residual that fails the `http` gate.
    #[test]
    fn pure_literal_url_resolves_without_env() {
        let uris = generate_target_uris(
            "\"http://ts-x-service:8000/api/v1\"",
            &AnalysisResult::default(),
        );
        assert_eq!(uris, vec!["http://ts-x-service:8000/api/v1".to_string()]);
    }

    /// Concatenated literals (a common Java pattern) also resolve env-free.
    #[test]
    fn concatenated_literals_resolve_without_env() {
        let uris = generate_target_uris(
            "\"http://ts-x-service:8000/api/\" + \"items\"",
            &AnalysisResult::default(),
        );
        assert_eq!(uris, vec!["http://ts-x-service:8000/api/items".to_string()]);
    }

    /// A variable with no binding (genuinely env-dependent) stays unresolved,
    /// so the call remains a residual -- the fix must not over-resolve.
    #[test]
    fn unbound_variable_stays_unresolved() {
        let uris = generate_target_uris("baseUrl", &AnalysisResult::default());
        assert_eq!(uris, vec!["{baseUrl}".to_string()]);
    }

    /// Unresolved operands become typed holes, like Python.
    #[test]
    fn unresolved_operand_becomes_hole() {
        let uris = generate_target_uris(
            "\"http://ts-order-service:12031/api/v1/orderservice/order/status/\" + orderId + \"/\" + status",
            &AnalysisResult::default(),
        );
        assert_eq!(
            uris,
            vec![
                "http://ts-order-service:12031/api/v1/orderservice/order/status/{orderId}/{status}"
                    .to_string()
            ]
        );
    }

    #[test]
    fn plus_inside_a_literal_does_not_split() {
        let uris = generate_target_uris("\"a+\" + x", &AnalysisResult::default());
        assert_eq!(uris, vec!["a+{x}".to_string()]);
    }

    #[test]
    fn lone_quote_does_not_panic() {
        let uris = generate_target_uris("\"", &AnalysisResult::default());
        assert_eq!(uris, vec!["{\"}".to_string()]);
    }

    #[test]
    fn empty_literal_part_resolves_to_empty_string() {
        let uris = generate_target_uris("\"\" + \"/api\"", &AnalysisResult::default());
        assert_eq!(uris, vec!["/api".to_string()]);
    }
}
