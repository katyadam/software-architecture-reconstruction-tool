//! Environment variable lookups in their language-neutral form.
//!
//! A lookup is a call of `ENV_LOOKUP` with the variable name and an optional literal
//! default. The evaluation environment holds the values the running service reads
//! under `key(name)`. Without the `ENV_READ` marker no deployment was read, and
//! lookups stay unresolved.

use std::collections::{BTreeSet, HashMap};

use models::ir::ast::Expr;

/// Callee name of a lookup. No source identifier starts with `$` in Python or Go.
pub const ENV_LOOKUP: &str = "$env";
/// Present in the environment when the deployment was read.
pub const ENV_READ: &str = "$env";

const VALUE_PREFIX: &str = "$env.";
const UNKNOWN_PREFIX: &str = "$env?";
const STAND_IN_PREFIX: &str = "$env~";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvLookup {
    pub name: String,
    pub default: Option<String>,
    /// The code has a default that is no literal, as in `os.getenv("X", DEFAULT)`.
    pub has_open_default: bool,
}

/// Environment facts of one source file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct EnvUse {
    /// Variables the file reads.
    pub reads: BTreeSet<String>,
    /// Per container the code describes: variable names and value expressions.
    pub containers: Vec<Vec<(String, String)>>,
}

impl EnvLookup {
    pub fn of(name: &str) -> Self {
        Self {
            name: name.to_string(),
            default: None,
            has_open_default: false,
        }
    }

    pub fn into_expr(self) -> Expr {
        Expr::Call {
            name: ENV_LOOKUP.to_string(),
            receiver: None,
            args: std::iter::once(self.name)
                .chain(self.default)
                .map(Expr::Literal)
                .collect(),
        }
    }

    pub(crate) fn from_args(args: &[Expr]) -> Option<Self> {
        let literal = |at: usize| match args.get(at) {
            Some(Expr::Literal(value)) => Some(value.clone()),
            _ => None,
        };
        Some(Self {
            name: literal(0)?,
            default: literal(1),
            has_open_default: false,
        })
    }

    /// Whether the code names something to use instead of an unset variable.
    pub fn has_default(&self) -> bool {
        self.has_open_default || self.default.as_ref().is_some_and(|text| !text.is_empty())
    }

    /// The deployed value, else the default in the code. A variable that is set to an
    /// unknown value has neither.
    pub fn value(&self, env: &HashMap<String, (Option<String>, Expr)>) -> Option<String> {
        if !env.contains_key(ENV_READ) || env.contains_key(&unknown_key(&self.name)) {
            return None;
        }
        let has_text = self.default.as_ref().is_some_and(|text| !text.is_empty());
        let is_replaced = has_text && env.contains_key(&stand_in_key(&self.name));
        match env.get(&key(&self.name)).filter(|_| !is_replaced) {
            Some((_, Expr::Literal(value))) => Some(value.clone()),
            _ => self.default.clone(),
        }
    }
}

/// Environment key of a deployed value.
pub fn key(name: &str) -> String {
    format!("{VALUE_PREFIX}{name}")
}

/// Environment key that marks a variable set to an unknown value.
pub fn unknown_key(name: &str) -> String {
    format!("{UNKNOWN_PREFIX}{name}")
}

/// Environment key that marks a value that a default in the code replaces.
pub fn stand_in_key(name: &str) -> String {
    format!("{STAND_IN_PREFIX}{name}")
}

/// The text of a constant whose lookup `source` has no known value.
pub fn hole(source: &str) -> String {
    format!("{{{source}}}")
}

/// Is `text` the `hole` of a lookup and nothing else?
pub fn is_hole(text: &str) -> bool {
    text.starts_with('{') && text.find('}') == Some(text.len() - 1) && !has_name_hole(text)
}

/// Is there a hole that names something of the code, as in `{base}/x`? That of a lookup has the
/// variable in quotes.
pub(crate) fn has_name_hole(text: &str) -> bool {
    let mut holes = text.split('{').skip(1);
    holes.any(|hole| {
        !hole
            .split('}')
            .next()
            .unwrap_or_default()
            .contains(['"', '\''])
    })
}

/// Whether an environment key belongs to this module, not to a source name.
pub fn is_env_key(name: &str) -> bool {
    name.starts_with(ENV_READ)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stand_in_counts_only_without_a_default() {
        let entry = |key: String| (key, (None, Expr::Literal("example".to_string())));
        let mut env = HashMap::from([entry(ENV_READ.to_string()), entry(key("X"))]);
        let lookup = |default: Option<&str>| EnvLookup {
            default: default.map(str::to_string),
            ..EnvLookup::of("X")
        };
        assert_eq!(lookup(Some("d")).value(&env).as_deref(), Some("example"));
        env.extend([entry(stand_in_key("X"))]);
        assert_eq!(lookup(Some("d")).value(&env).as_deref(), Some("d"));
        for default in [None, Some("")] {
            assert_eq!(lookup(default).value(&env).as_deref(), Some("example"));
        }
    }
}
