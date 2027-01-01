use models::ir::ast::Expr;
use statix::symbolic::AnalysisResult;

type ResolvedPart = Vec<String>;

/// Resolves a JS template-literal URI into every possible concrete URI.
///
/// The template is the content of a backtick string (backticks already stripped),
/// with `${expr}` interpolations. Each expression is looked up in the symbolic
/// `analysis_result` environment:
/// - Expressions mapped to a single `Expr::Literal` produce one value.
/// - Expressions mapped to `Expr::Joined` expand the result set.
/// - Unknown expressions fall back to the expression text (same as Java).
///
/// Resolved parts are combined via Cartesian product — a template with two
/// `Joined` expressions of sizes 2 and 3 produces 6 URIs.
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
    let mut parts = Vec::new();
    let mut literal_buf = String::new();
    let mut chars = template.chars().peekable();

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
            let resolved = match analysis_result.final_env.get(&expr) {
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
                _ => vec![expr],
            };
            parts.push(resolved);
        } else {
            literal_buf.push(c);
        }
    }
    if !literal_buf.is_empty() {
        parts.push(vec![literal_buf]);
    }
    parts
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

    #[test]
    fn plain_string_no_interpolation() {
        let uris = generate_target_uris("/api/users", &empty());
        assert_eq!(uris, vec!["/api/users"]);
    }

    #[test]
    fn unresolvable_expression_falls_back_to_expr_text() {
        // userId not in env → keeps "userId" literally, same as Java's fallback
        let uris = generate_target_uris("/api/users/${userId}/orders", &empty());
        assert_eq!(uris, vec!["/api/users/userId/orders"]);
    }

    #[test]
    fn resolved_constant_substituted() {
        let uris = generate_target_uris(
            "${BASE_URL}/api/orders",
            &env(&[("BASE_URL", "http://order-service")]),
        );
        assert_eq!(uris, vec!["http://order-service/api/orders"]);
    }

    #[test]
    fn joined_values_produce_cartesian_product() {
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
    fn complex_member_expression_falls_back() {
        // `this.baseUrl` is not in the env → kept as-is
        let uris = generate_target_uris("${this.baseUrl}/api/orders", &empty());
        assert_eq!(uris, vec!["this.baseUrl/api/orders"]);
    }
}
