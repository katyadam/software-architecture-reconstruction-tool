//! Callable lookup abstraction used by the symbolic evaluator.
//!
//! The evaluator only needs to fetch a callable by key and enumerate the keys
//! (for closest-match resolution), so it works against [`CallableLookup`]
//! rather than a concrete map. This lets callers layer a small file-local map
//! over a large project-wide map without cloning the latter for every file.

use std::collections::HashMap;

use models::ParsedCallable;

/// Read-only view over callables keyed by mangled header (or hash).
pub trait CallableLookup {
    fn get(&self, key: &str) -> Option<&ParsedCallable>;

    /// Every key the lookup resolves, each exactly once.
    fn keys(&self) -> Box<dyn Iterator<Item = &str> + '_>;

    fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

impl CallableLookup for HashMap<String, ParsedCallable> {
    fn get(&self, key: &str) -> Option<&ParsedCallable> {
        HashMap::get(self, key)
    }

    fn keys(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        Box::new(HashMap::keys(self).map(String::as_str))
    }

    fn contains_key(&self, key: &str) -> bool {
        HashMap::contains_key(self, key)
    }
}

/// An owned local map layered over a borrowed global map: local entries
/// shadow global entries with the same key.
#[derive(Debug, Clone)]
pub struct LayeredCallables<'a> {
    local: HashMap<String, ParsedCallable>,
    global: &'a HashMap<String, ParsedCallable>,
}

impl<'a> LayeredCallables<'a> {
    pub fn new(global: &'a HashMap<String, ParsedCallable>) -> Self {
        Self {
            local: HashMap::new(),
            global,
        }
    }

    /// Insert into the local layer, shadowing any global entry with this key.
    pub fn insert(&mut self, key: String, callable: ParsedCallable) {
        self.local.insert(key, callable);
    }
}

impl CallableLookup for LayeredCallables<'_> {
    fn get(&self, key: &str) -> Option<&ParsedCallable> {
        self.local.get(key).or_else(|| self.global.get(key))
    }

    fn keys(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        let shadowed = |k: &&String| !self.local.contains_key(k.as_str());
        Box::new(
            self.local
                .keys()
                .chain(self.global.keys().filter(shadowed))
                .map(String::as_str),
        )
    }

    fn contains_key(&self, key: &str) -> bool {
        self.local.contains_key(key) || self.global.contains_key(key)
    }
}

#[cfg(test)]
mod tests {
    use models::{Callable, Namespace, ir::ast::CallableAst};

    use super::*;

    fn pc(name: &str) -> ParsedCallable {
        ParsedCallable {
            metadata: Callable {
                name: name.to_string(),
                signature: String::new(),
                namespace: Namespace::Module(String::new()),
                parameters: vec![],
                return_type: None,
                is_async: false,
                is_constructor: false,
                hash: String::new(),
                file_path: String::new(),
            },
            ast: CallableAst {
                statements: vec![],
                nested: vec![],
            },
        }
    }

    #[test]
    fn local_shadows_global_and_keys_are_unique() {
        let global: HashMap<String, ParsedCallable> = [("a()", "global_a"), ("b()", "global_b")]
            .into_iter()
            .map(|(k, n)| (k.to_string(), pc(n)))
            .collect();
        let mut layered = LayeredCallables::new(&global);
        layered.insert("a()".to_string(), pc("local_a"));
        layered.insert("c()".to_string(), pc("local_c"));

        assert_eq!(layered.get("a()").unwrap().metadata.name, "local_a");
        assert_eq!(layered.get("b()").unwrap().metadata.name, "global_b");
        assert_eq!(layered.get("c()").unwrap().metadata.name, "local_c");
        assert!(layered.get("d()").is_none());

        let mut keys: Vec<&str> = layered.keys().collect();
        keys.sort_unstable();
        assert_eq!(keys, ["a()", "b()", "c()"]);
    }
}
