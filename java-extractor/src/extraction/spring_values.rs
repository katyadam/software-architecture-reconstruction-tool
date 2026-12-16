//! Spring `@Value("${key}") T name` fields and parameters.

use std::{collections::HashMap, sync::OnceLock};

use regex::Regex;

const VALUE_ANNOTATION_PATTERN: &str = r#"@Value\s*\(\s*"(?P<placeholder>\$\{[^"]+\})"\s*\)\s+(?:(?:private|public|protected|final)\s+)*(?:[\w<>?,\s]+\s+)?(?P<name>[A-Za-z_][A-Za-z0-9_]*)"#;

/// Field or parameter name -> its placeholder, kept as `${key}` for
/// `models::placeholders` to resolve once property scopes are known.
pub fn value_placeholders(code: &str) -> HashMap<String, String> {
    static VALUE_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(re) = VALUE_RE
        .get_or_init(|| Regex::new(VALUE_ANNOTATION_PATTERN).ok())
        .as_ref()
    else {
        return HashMap::new();
    };
    re.captures_iter(code)
        .filter_map(|c| {
            let name = c.name("name")?.as_str().to_string();
            let placeholder = c.name("placeholder")?.as_str().trim().to_string();
            Some((name, placeholder))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructor_parameter_and_field() {
        let code = r#"
            @Value("${topic.name.order}") private String orderTopic;
            public P(@Value("${topic.name.stock}") String stockTopic, @Value("${n}") final long n) {}
        "#;
        let got = value_placeholders(code);
        assert_eq!(got["orderTopic"], "${topic.name.order}");
        assert_eq!(got["stockTopic"], "${topic.name.stock}");
        assert_eq!(got["n"], "${n}");
    }
}
