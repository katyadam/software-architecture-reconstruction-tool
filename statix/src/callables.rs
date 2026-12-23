//! Callable lookup abstraction used by the symbolic evaluator.
//!
//! The evaluator only needs to fetch a callable by key and enumerate the keys
//! (for closest-match resolution), so it works against [`CallableLookup`]
//! rather than a concrete map. This lets callers layer a small file-local map
//! over a large project-wide map without cloning the latter for every file.
//!
//! Closest-match resolution goes through [`CallableLookup::visit_candidates`].
//! [`IndexedCallables`] and [`LayeredCallables`] answer it from a
//! [`CallableIndex`], so a call only looks at callables with its name.

use std::collections::HashMap;

use models::ParsedCallable;

use crate::{matcher::parse_callable_header_manual, symbolic::VarType};

/// Read-only view over callables keyed by mangled header (or hash).
pub trait CallableLookup {
    fn get(&self, key: &str) -> Option<&ParsedCallable>;

    /// Every key the lookup resolves, each exactly once.
    fn keys(&self) -> Box<dyn Iterator<Item = &str> + '_>;

    fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Call `visit(header, params)` for every key that parses as a callable
    /// header named `name`. The default scans and parses every key.
    fn visit_candidates(&self, name: &str, visit: &mut dyn FnMut(&str, &[VarType])) {
        for key in self.keys() {
            if let Some((cur_name, params)) = parse_callable_header_manual(key)
                && cur_name == name
            {
                visit(key, &params);
            }
        }
    }
}

/// Callable headers bucketed by method name, with their parameters parsed.
///
/// Keys that do not parse as a header (e.g. hashes) are left out: they never
/// match a call by name.
#[derive(Debug, Clone, Default)]
pub struct CallableIndex {
    by_name: HashMap<String, Vec<(String, Vec<VarType>)>>,
}

impl CallableIndex {
    pub fn build<'k>(keys: impl IntoIterator<Item = &'k str>) -> Self {
        let mut index = Self::default();
        for key in keys {
            index.add(key);
        }
        index
    }

    /// Add `key`; the caller makes sure each key is added once.
    pub fn add(&mut self, key: &str) {
        if let Some((name, params)) = parse_callable_header_manual(key) {
            self.by_name
                .entry(name)
                .or_default()
                .push((key.to_string(), params));
        }
    }

    /// Every indexed header named `name`, with its parsed parameters.
    pub fn candidates(&self, name: &str) -> impl Iterator<Item = (&str, &[VarType])> {
        self.by_name
            .get(name)
            .into_iter()
            .flatten()
            .map(|(header, params)| (header.as_str(), params.as_slice()))
    }
}

/// A borrowed project-wide map together with its [`CallableIndex`].
#[derive(Debug, Clone)]
pub struct IndexedCallables<'a> {
    map: &'a HashMap<String, ParsedCallable>,
    index: CallableIndex,
}

impl<'a> IndexedCallables<'a> {
    pub fn new(map: &'a HashMap<String, ParsedCallable>) -> Self {
        let index = CallableIndex::build(map.keys().map(String::as_str));
        Self { map, index }
    }
}

impl CallableLookup for IndexedCallables<'_> {
    fn get(&self, key: &str) -> Option<&ParsedCallable> {
        self.map.get(key)
    }

    fn keys(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        Box::new(self.map.keys().map(String::as_str))
    }

    fn contains_key(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    fn visit_candidates(&self, name: &str, visit: &mut dyn FnMut(&str, &[VarType])) {
        for (header, params) in self.index.candidates(name) {
            visit(header, params);
        }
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
    local_index: CallableIndex,
    global: &'a IndexedCallables<'a>,
}

impl<'a> LayeredCallables<'a> {
    pub fn new(global: &'a IndexedCallables<'a>) -> Self {
        Self {
            local: HashMap::new(),
            local_index: CallableIndex::default(),
            global,
        }
    }

    /// Insert into the local layer, shadowing any global entry with this key.
    pub fn insert(&mut self, key: String, callable: ParsedCallable) {
        if !self.local.contains_key(&key) {
            self.local_index.add(&key);
        }
        self.local.insert(key, callable);
    }
}

impl CallableLookup for LayeredCallables<'_> {
    fn get(&self, key: &str) -> Option<&ParsedCallable> {
        self.local.get(key).or_else(|| self.global.map.get(key))
    }

    fn keys(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        let shadowed = |k: &&str| !self.local.contains_key(*k);
        Box::new(
            self.local
                .keys()
                .map(String::as_str)
                .chain(self.global.map.keys().map(String::as_str).filter(shadowed)),
        )
    }

    fn contains_key(&self, key: &str) -> bool {
        self.local.contains_key(key) || self.global.map.contains_key(key)
    }

    fn visit_candidates(&self, name: &str, visit: &mut dyn FnMut(&str, &[VarType])) {
        for (header, params) in self.local_index.candidates(name) {
            visit(header, params);
        }
        for (header, params) in self.global.index.candidates(name) {
            if !self.local.contains_key(header) {
                visit(header, params);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use models::{Callable, Namespace, ir::ast::CallableAst};

    use super::*;
    use crate::matcher::find_closest_callable_impl;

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
                start: 0,
            },
        }
    }

    #[test]
    fn local_shadows_global_and_keys_are_unique() {
        let global: HashMap<String, ParsedCallable> = [("a()", "global_a"), ("b()", "global_b")]
            .into_iter()
            .map(|(k, n)| (k.to_string(), pc(n)))
            .collect();
        let indexed = IndexedCallables::new(&global);
        let mut layered = LayeredCallables::new(&indexed);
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

    /// The matcher before #148: scan and parse every key.
    fn old_scan(
        map: &HashMap<String, ParsedCallable>,
        name: &str,
        params: &[VarType],
    ) -> Option<String> {
        let mut highest = 0;
        let mut winner: Option<&str> = None;
        for header in map.keys().map(String::as_str) {
            let Some((cur_name, cur_params)) = parse_callable_header_manual(header) else {
                continue;
            };
            if cur_name != name || cur_params.len() != params.len() {
                continue;
            }
            let matched = params
                .iter()
                .zip(&cur_params)
                .filter(|(a, b)| a == b)
                .count();
            if winner.is_none_or(|w| matched > highest || (matched == highest && header < w)) {
                highest = matched;
                winner = Some(header);
            }
        }
        winner.map(str::to_string)
    }

    #[test]
    fn index_matches_old_scan_with_overload_and_tie() {
        let keys = [
            "get(String)",
            "int get(String)",
            "String get(String)",
            "get(String, int)",
            "get(String, long)",
            "get(int)",
            "find(String)",
            "a1b2c3",
        ];
        let global: HashMap<String, ParsedCallable> =
            keys.iter().map(|k| (k.to_string(), pc(k))).collect();
        let indexed = IndexedCallables::new(&global);
        let mut layered = LayeredCallables::new(&indexed);
        layered.insert("get(String)".to_string(), pc("local_get"));

        let s = || Some("String".to_string());
        let calls: Vec<(&str, Vec<VarType>)> = vec![
            ("get", vec![s()]),
            ("get", vec![Some("int".to_string())]),
            ("get", vec![None]),
            ("get", vec![s(), Some("Long".to_string())]),
            ("get", vec![s(), Some("long".to_string())]),
            ("get", vec![]),
            ("find", vec![s()]),
            ("missing", vec![s()]),
        ];
        for (name, params) in &calls {
            let expected = old_scan(&global, name, params);
            assert_eq!(find_closest_callable_impl(&global, name, params), expected);
            assert_eq!(find_closest_callable_impl(&indexed, name, params), expected);
            assert_eq!(find_closest_callable_impl(&layered, name, params), expected);
        }
        // Overload: arity picks the bucket entry; tie: the smallest key wins.
        let tie = find_closest_callable_impl(&indexed, "get", &[s(), Some("Long".to_string())]);
        assert_eq!(tie.as_deref(), Some("get(String, int)"));
        let tie = find_closest_callable_impl(&indexed, "get", &[None]);
        assert_eq!(tie.as_deref(), Some("String get(String)"));
    }
}
