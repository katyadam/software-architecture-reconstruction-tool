//! The constant that an attribute most likely reads, by its name.

use std::cmp::Reverse;

use statix::env_lookup::is_env_key;

use crate::pipeline::pass3::{
    environment::file_env::Env,
    messages::edges::{ATTRIBUTE_SEPARATOR, expr_to_string},
};

const SERVICE_PATH_SEPARATORS: &[char] = &['/', '\\', '-', '_'];
const ENVIRONMENT_NAME_SEPARATOR: &str = "_";

/// Resolves an attribute by matching environment names and preferring the local service.
/// Also tells whether the name is the attribute's own, not one that only ends in it.
pub(super) fn resolve_from_env_by_attr(
    raw: &str,
    file_path: &str,
    env: &Env,
) -> Option<(bool, String)> {
    let attr = raw
        .rsplit(ATTRIBUTE_SEPARATOR)
        .next()
        .unwrap_or(raw)
        .to_ascii_uppercase();
    if attr.is_empty() {
        return None;
    }

    let mut candidates = env
        .iter()
        .filter(|(name, _)| !is_env_key(name))
        .filter_map(|(name, (_, expr))| {
            let upper_name = name.to_ascii_uppercase();
            if upper_name == attr
                || upper_name.ends_with(&format!("{ENVIRONMENT_NAME_SEPARATOR}{attr}"))
            {
                expr_to_string(expr).map(|value| (name.as_str(), value))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();

    if candidates.is_empty() {
        return None;
    }

    // Exact name first, then the local service, then name: never map order (#157).
    candidates.sort_by_cached_key(|(name, _)| {
        (
            !name.eq_ignore_ascii_case(&attr),
            Reverse(service_name_score(name, file_path)),
            *name,
        )
    });

    let (name, value) = candidates.into_iter().next()?;
    Some((name.eq_ignore_ascii_case(&attr), value))
}

/// Scores how strongly an environment name matches the service path.
fn service_name_score(env_name: &str, file_path: &str) -> usize {
    let env_name = env_name.to_ascii_lowercase();
    file_path
        .split(SERVICE_PATH_SEPARATORS)
        .filter(|part| part.len() > 2 && env_name.contains(&part.to_ascii_lowercase()))
        .count()
}

#[cfg(test)]
mod tests {
    use models::ir::ast::Expr;

    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> Env {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), (None, Expr::Literal(v.to_string()))))
            .collect()
    }

    #[test]
    fn env_by_attr_prefers_exact_name_over_suffix() {
        let pairs = [
            ("MODEL_CONTROL_TOPIC", "model"),
            ("CONTROL_TOPIC", "control"),
            ("DATA_CONTROL_TOPIC", "data"),
        ];
        for _ in 0..50 {
            let got = resolve_from_env_by_attr(
                "settings.CONTROL_TOPIC",
                "backend/automl/views/datasources.py",
                &env_of(&pairs),
            );
            assert_eq!(got, Some((true, "control".to_string())));
        }
    }

    #[test]
    fn env_by_attr_breaks_suffix_ties_by_name() {
        let pairs = [
            ("MODEL_CONTROL_TOPIC", "model"),
            ("DATA_CONTROL_TOPIC", "data"),
        ];
        for _ in 0..50 {
            let got = resolve_from_env_by_attr("settings.CONTROL_TOPIC", "a/b.py", &env_of(&pairs));
            assert_eq!(got, Some((false, "data".to_string())));
        }
    }

    #[test]
    fn env_by_attr_exact_name_beats_local_service_score() {
        // FEDERATED_CONTROL_TOPIC scores 1 on this path; the exact name still wins.
        let pairs = [
            ("FEDERATED_CONTROL_TOPIC", "local"),
            ("CONTROL_TOPIC", "control"),
        ];
        for _ in 0..50 {
            let got = resolve_from_env_by_attr(
                "settings.CONTROL_TOPIC",
                "federated/automl/views.py",
                &env_of(&pairs),
            );
            assert_eq!(got, Some((true, "control".to_string())));
        }
    }
}
