use std::{cmp::Reverse, collections::HashMap};

use env_scraper::{
    ScopedEnv,
    scoped::{OwnValue, Ownership},
};
use models::ir::{ast::Expr, project::ConstantValue};
use strsim::levenshtein;

/// Convert project constants to the initial symbolic evaluation environment.
///
/// Quoted string values have their surrounding quotes stripped so that
/// `BASE_URL = "/api/v1"` becomes `Expr::Literal("/api/v1")`.
///
/// All constants are assigned dtype `"String"` regardless of their actual type.
/// Numeric and boolean constants are represented correctly as `Expr::Literal` values
/// but carry a `String` dtype, which is intentional for URI concat purposes.
pub(crate) fn constants_to_env(
    constants: &HashMap<String, ConstantValue>,
) -> HashMap<String, (Option<String>, Expr)> {
    constants
        .iter()
        .map(|(name, cv)| {
            let value = cv.value.trim_matches(|c| c == '"' || c == '\'').to_string();
            (
                name.clone(),
                (Some("String".to_string()), Expr::Literal(value)),
            )
        })
        .collect()
}

// Maximum normalized edit distance (dist / shorter_length) for the Levenshtein fallback.
const LEVENSHTEIN_THRESHOLD: f32 = 0.25;

/// The external values one source file sees for its settings attributes.
pub(crate) struct SettingValues<'a> {
    /// Given by the user, for the whole project.
    explicit: HashMap<&'a str, &'a str>,
    /// Scraped values in scope of the file, nearest owner first.
    own: Vec<OwnValue<'a>>,
    /// Everything, other services' values included.
    all: HashMap<String, String>,
}

impl<'a> SettingValues<'a> {
    pub(crate) fn of(
        file: &str,
        external_constants: &'a HashMap<String, String>,
        scraped: &'a ScopedEnv,
    ) -> Self {
        let mut all = scraped.for_file(file);
        all.extend(external_constants.clone());
        Self {
            explicit: external_constants
                .iter()
                .filter(|(name, _)| !scraped.contains(name))
                .map(|(name, value)| (name.as_str(), value.as_str()))
                .collect(),
            own: scraped.own(file),
            all,
        }
    }

    /// Explicit value of that exact name, then the service's own (nearest owner,
    /// exact name before suffix), then any (#101). A suffix match beside the sources
    /// comes last: `POSTGRES_HOST` of a sidecar is no `host`.
    pub(crate) fn lookup(&self, attr_name: &str) -> Option<String> {
        let attr = attr_name.to_ascii_lowercase();
        let suffix = format!("_{attr}");
        let explicit = self
            .explicit
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(&attr))
            .min()
            .map(|(_, value)| value.to_string());
        explicit
            .or_else(|| {
                self.own
                    .iter()
                    .map(|own| (own, own.name.to_ascii_lowercase()))
                    .filter(|(_, name)| *name == attr || name.ends_with(&suffix))
                    .min_by_key(|(own, name)| {
                        let (_, Reverse((how, _))) = own.nearness;
                        let suffix = *name != attr;
                        let last = suffix && how == Ownership::Beside;
                        (last, Reverse(own.nearness), suffix)
                    })
                    .map(|(own, _)| own.value.to_string())
            })
            .or_else(|| derive_constant_value_by_external_constants(attr_name, &self.all))
    }
}

/// Match a entity attribute name to a value in `external_constants`.
///
/// Two-phase lookup:
///
/// 1. **Suffix match** — prefixes often used for environment variables of any length.
///    `env_prefix = "mds_"` means `Settings.es_url` reads from `MDS_ES_URL`.
///    Exact name wins, then the lowest-named suffix match.
///
/// 2. **Levenshtein fallback** — catches slight mismatches (alternate casing
///    schemes, minor typos). Distance is normalized by the shorter string length
///    so prefix length does not inflate the tolerance window.
pub(crate) fn derive_constant_value_by_external_constants(
    attr_name: &str,
    external_constants: &HashMap<String, String>,
) -> Option<String> {
    let attr = attr_name.to_ascii_lowercase();
    let suffix_candidate = format!("_{attr}");
    // Sorted by name so ties never fall to map order (#157).
    let mut sorted: Vec<_> = external_constants.iter().collect();
    sorted.sort();

    sorted
        .iter()
        .find(|(name, _)| name.to_ascii_lowercase() == attr)
        .or_else(|| {
            sorted
                .iter()
                .find(|(name, _)| name.to_ascii_lowercase().ends_with(&suffix_candidate))
        })
        .map(|(_, value)| (*value).clone())
        .or_else(|| closest_by_levenshtein(&attr, &sorted))
}

/// Value of the closest name within `LEVENSHTEIN_THRESHOLD`; ties go to the first (sorted) name.
fn closest_by_levenshtein(attr: &str, sorted: &[(&String, &String)]) -> Option<String> {
    sorted
        .iter()
        .filter_map(|(name, value)| {
            let env = name.to_ascii_lowercase();
            let min_len = attr.len().min(env.len()) as f32;
            if min_len == 0.0 {
                return None;
            }
            let normalized = levenshtein(attr, &env) as f32 / min_len;
            (normalized < LEVENSHTEIN_THRESHOLD).then_some((normalized, *value))
        })
        .min_by(|(left, _), (right, _)| left.total_cmp(right))
        .map(|(_, value)| value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_derive_constant_exact_suffix_short_prefix() {
        let mut external_constants = HashMap::new();
        external_constants.insert("MDS_AAA_URL".to_string(), "http://aaa.cz".to_string());
        assert_eq!(
            derive_constant_value_by_external_constants("aaa_url", &external_constants),
            Some("http://aaa.cz".to_string())
        );
    }

    #[test]
    fn test_derive_constant_exact_suffix_long_prefix() {
        let mut external_constants = HashMap::new();
        external_constants.insert(
            "SOME_LONG_PREFIX_AAA_URL".to_string(),
            "http://aaa.cz".to_string(),
        );
        assert_eq!(
            derive_constant_value_by_external_constants("aaa_url", &external_constants),
            Some("http://aaa.cz".to_string())
        );
    }

    #[test]
    fn test_derive_constant_exact_match_no_prefix() {
        let mut external_constants = HashMap::new();
        external_constants.insert("AAA_URL".to_string(), "http://aaa.cz".to_string());
        assert_eq!(
            derive_constant_value_by_external_constants("aaa_url", &external_constants),
            Some("http://aaa.cz".to_string())
        );
    }

    #[test]
    fn test_derive_constant_no_match() {
        let mut external_constants = HashMap::new();
        external_constants.insert("TOTALLY_UNRELATED".to_string(), "http://x.cz".to_string());
        assert_eq!(
            derive_constant_value_by_external_constants("aaa_url", &external_constants),
            None
        );
    }

    #[test]
    fn test_derive_constant_short_attr_matches_by_suffix() {
        // `url` matches `BASE_SERVICE_URL` via the `_url` word-boundary suffix.
        // If the pydantic env_prefix is `BASE_SERVICE_`, Settings.url -> BASE_SERVICE_URL.
        let mut external_constants = HashMap::new();
        external_constants.insert("BASE_SERVICE_URL".to_string(), "http://svc".to_string());
        assert_eq!(
            derive_constant_value_by_external_constants("url", &external_constants),
            Some("http://svc".to_string())
        );
    }

    fn map_of(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn test_derive_constant_exact_beats_suffix() {
        let pairs = [
            ("MODEL_CONTROL_TOPIC", "model"),
            ("CONTROL_TOPIC", "control"),
        ];
        for _ in 0..50 {
            assert_eq!(
                derive_constant_value_by_external_constants("control_topic", &map_of(&pairs)),
                Some("control".to_string())
            );
        }
    }

    #[test]
    fn test_derive_constant_suffix_tie_breaks_by_name() {
        let pairs = [
            ("MODEL_CONTROL_TOPIC", "model"),
            ("DATA_CONTROL_TOPIC", "data"),
        ];
        for _ in 0..50 {
            assert_eq!(
                derive_constant_value_by_external_constants("control_topic", &map_of(&pairs)),
                Some("data".to_string())
            );
        }
    }

    #[test]
    fn test_derive_constant_levenshtein_tie_breaks_by_name() {
        // Both at distance 1 from `service_urls`.
        let pairs = [("SERVICE_URLX", "x"), ("SERVICE_URLA", "a")];
        for _ in 0..50 {
            assert_eq!(
                derive_constant_value_by_external_constants("service_urls", &map_of(&pairs)),
                Some("a".to_string())
            );
        }
    }
}
