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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvLookup {
    pub name: String,
    pub default: Option<String>,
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

    pub fn from_expr(expr: &Expr) -> Option<Self> {
        match expr {
            Expr::Call { name, args, .. } if name == ENV_LOOKUP => Self::from_args(args),
            _ => None,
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
        })
    }

    /// The deployed value, else the default in the code. A variable that is set to an
    /// unknown value has neither.
    pub fn value(&self, env: &HashMap<String, (Option<String>, Expr)>) -> Option<String> {
        if !env.contains_key(ENV_READ) || env.contains_key(&unknown_key(&self.name)) {
            return None;
        }
        match env.get(&key(&self.name)) {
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

/// Whether an environment key belongs to this module, not to a source name.
pub fn is_env_key(name: &str) -> bool {
    name.starts_with(ENV_READ)
}
