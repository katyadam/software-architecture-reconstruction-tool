use models::ir::ast::Expr;
use statix::symbolic::AnalysisResult;

type ResolvedPart = Vec<String>;

/// Resolves a JS URL expression into every possible concrete URI.
///
/// Handles three expression forms produced by JS extractors:
/// - Template literals (backticks stripped): `${expr}/api` — split on `${...}`.
/// - String concatenation: `'/api/' + userId` — split on `+`.
/// - Plain strings / bare identifiers: `/api/users` or `baseUrl` — look up in env.
///
/// Each expression is resolved against the symbolic `analysis_result` environment.
/// Unknown variables fall back to their expression text (same as Java).
/// Results are Cartesian-product combined, so two `Joined` parts of sizes 2 and 3
/// produce 6 URIs.
pub fn generate_target_uris(template: &str, analysis_result: &AnalysisResult) -> Vec<String> {
    let parts = get_resolved_parts(template, analysis_result);
    parts
        .into_iter()
        .fold(vec!["".to_string()], |acc, parts| {
            let mut next = Vec::new();
            for base in &acc {
                for part in &parts {
                    next.push(format!("{}{}", base, part));
                }
            }
            next
        })
}

fn get_resolved_parts(template: &str, analysis_result: &AnalysisResult) -> Vec<ResolvedPart> {
    if template.contains("${") {
        // Template literal content (backticks already stripped by Pass 1).
        get_template_literal_parts(template, analysis_result)
    } else if template.contains(" + ") {
        // String concatenation: `'/api/' + userId`.
        get_concatenation_parts(template, analysis_result)
    } else {
        // Plain resolved string or bare identifier — look up in env with fallback.
        let resolved = match analysis_result.final_env.get(template) {
            Some((_, Expr::Literal(s))) => s.clone(),
            _ => template.to_string(),
        };
        vec![vec![resolved]]
    }
}

/// Splits a template literal (backticks already stripped) on `${expr}` boundaries
/// and resolves each interpolated expression.
fn get_template_literal_parts(content: &str, analysis_result: &AnalysisResult) -> Vec<ResolvedPart> {
    let mut parts = Vec::new();
    let mut literal_buf = String::new();
    let mut chars = content.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '$' && chars.peek() == Some(&'{') {
            chars.next(); // consume '{'
            let mut expr = String::new();
            for c2 in chars.by_ref() {
                if c2 == '}' {
                    break;
                }
                expr.push(c2);
            }
            if !literal_buf.is_empty() {
                parts.push(vec![literal_buf.clone()]);
                literal_buf.clear();
            }
            parts.push(resolve_expr(&expr, analysis_result));
        } else {
            literal_buf.push(c);
        }
    }
    if !literal_buf.is_empty() {
        parts.push(vec![literal_buf]);
    }
    parts
}

/// Splits a JS string-concatenation expression on `+` and resolves each part.
fn get_concatenation_parts(template: &str, analysis_result: &AnalysisResult) -> Vec<ResolvedPart> {
    template
        .split('+')
        .map(|part| {
            let part = part.trim();
            // String literal part: strip surrounding quotes.
            if part.len() >= 2 {
                let first = part.chars().next().unwrap();
                let last = part.chars().last().unwrap();
                if (first == '"' && last == '"') || (first == '\'' && last == '\'') {
                    return vec![part[1..part.len() - 1].to_string()];
                }
            }
            resolve_expr(part, analysis_result)
        })
        .collect()
}

fn resolve_expr(expr: &str, analysis_result: &AnalysisResult) -> ResolvedPart {
    match analysis_result.final_env.get(expr) {
        Some((_, Expr::Literal(s))) => vec![s.clone()],
        Some((_, Expr::Joined { vals })) => vals
            .iter()
            .filter_map(|v| {
                if let Expr::Literal(s) = v {
                    Some(s.clone())
                } else {
                    None
                }
            })
            .collect(),
        _ => vec![expr.to_string()],
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn env(pairs: &[(&str, &str)]) -> AnalysisResult {
        let final_env = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), (None, Expr::Literal(v.to_string()))))
            .collect::<HashMap<_, _>>();
        AnalysisResult {
            return_value: Expr::Literal(String::new()),
            final_env,
        }
    }

    fn empty() -> AnalysisResult {
        env(&[])
    }

    // ── Template literal tests ────────────────────────────────────────────

    #[test]
    fn plain_string_no_interpolation() {
        let uris = generate_target_uris("/api/users", &empty());
        assert_eq!(uris, vec!["/api/users"]);
    }

    #[test]
    fn template_unresolvable_falls_back_to_expr_text() {
        let uris = generate_target_uris("/api/users/${userId}/orders", &empty());
        assert_eq!(uris, vec!["/api/users/userId/orders"]);
    }

    #[test]
    fn template_resolved_constant() {
        let uris = generate_target_uris(
            "${BASE_URL}/api/orders",
            &env(&[("BASE_URL", "http://order-service")]),
        );
        assert_eq!(uris, vec!["http://order-service/api/orders"]);
    }

    #[test]
    fn template_joined_values_cartesian_product() {
        let analysis = AnalysisResult {
            return_value: Expr::Literal(String::new()),
            final_env: HashMap::from([(
                "version".to_string(),
                (
                    None,
                    Expr::Joined {
                        vals: vec![
                            Expr::Literal("v1".to_string()),
                            Expr::Literal("v2".to_string()),
                        ],
                    },
                ),
            )]),
        };
        let mut uris = generate_target_uris("/api/${version}/users", &analysis);
        uris.sort();
        assert_eq!(uris, vec!["/api/v1/users", "/api/v2/users"]);
    }

    #[test]
    fn template_member_expression_falls_back() {
        let uris = generate_target_uris("${this.baseUrl}/api/orders", &empty());
        assert_eq!(uris, vec!["this.baseUrl/api/orders"]);
    }

    // ── Concatenation tests ───────────────────────────────────────────────

    #[test]
    fn concat_unresolvable_variable() {
        // `'/api/users/' + id` — id not in env → fallback to "id"
        let uris = generate_target_uris("'/api/users/' + id", &empty());
        assert_eq!(uris, vec!["/api/users/id"]);
    }

    #[test]
    fn concat_resolved_variable() {
        let uris = generate_target_uris(
            "BASE + '/api/orders'",
            &env(&[("BASE", "http://order-service")]),
        );
        assert_eq!(uris, vec!["http://order-service/api/orders"]);
    }

    #[test]
    fn concat_three_parts() {
        let uris = generate_target_uris(
            "'/api/users/' + userId + '/orders'",
            &empty(),
        );
        assert_eq!(uris, vec!["/api/users/userId/orders"]);
    }
}
