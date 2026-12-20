//! Spring servlet context path: the prefix every endpoint of a module is served under.

use models::placeholders::Properties;

/// Boot 2 keys first, then Boot 1; both spellings Spring's relaxed binding accepts.
const KEYS: &[&str] = &[
    "server.servlet.context-path",
    "server.servlet.contextPath",
    "server.context-path",
    "server.contextPath",
];

/// The module's raw context path, `None` when unset; may hold placeholders.
pub fn context_path(props: &Properties) -> Option<&str> {
    KEYS.iter().find_map(|k| props.get(*k)).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(k: &str, v: &str) -> Properties {
        Properties::from([(k.to_string(), v.to_string())])
    }

    #[test]
    fn boot2_and_boot1_keys() {
        let p = props("server.servlet.context-path", "/statistics");
        assert_eq!(context_path(&p), Some("/statistics"));
        assert_eq!(context_path(&props("server.contextPath", "/")), Some("/"));
    }

    #[test]
    fn management_base_path_ignored() {
        let p = props("management.endpoints.web.base-path", "/api");
        assert_eq!(context_path(&p), None);
    }
}
