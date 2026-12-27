//! Environment variable lookups in their language-neutral form.
//!
//! A lookup is a call of `ENV_LOOKUP` with the variable name and an optional default, a
//! literal or the expression for it. The evaluation environment holds the values the
//! running service reads under `key(name)`. Without the `ENV_READ` marker no deployment
//! was read, and lookups stay unresolved.

use std::collections::{BTreeSet, HashMap};

use models::{interaction_kind::is_reflexive, ir::ast::Expr};

use crate::or_value::is_flag_text;

/// Callee name of a lookup. No source identifier starts with `$` in Python or Go.
pub const ENV_LOOKUP: &str = "$env";
/// Present in the environment when the deployment was read.
pub const ENV_READ: &str = "$env";

/// Present instead of `ENV_READ` where the code is of no service, so that several can run it.
pub const ENV_SHARED: &str = "$env!";

const VALUE_PREFIX: &str = "$env.";
const STAND_IN_PREFIX: &str = "$env~";
const UNKNOWN_PREFIX: &str = "$env?";
const FIELD_PREFIX: &str = "$env=";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvLookup {
    pub name: String,
    pub default: Option<String>,
    /// Source of a default that is no literal, as in `os.getenv("X", DEFAULT)`.
    pub open_default: Option<String>,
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
            open_default: None,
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
            open_default: None,
        })
    }

    /// Whether the code names something to use instead of an unset variable.
    pub fn has_default(&self) -> bool {
        self.open_default.is_some() || self.default.as_ref().is_some_and(|text| !text.is_empty())
    }

    /// The deployed value, else the default in the code. A variable that is set to an
    /// unknown value has neither.
    pub fn value(&self, env: &HashMap<String, (Option<String>, Expr)>) -> Option<String> {
        if !env.contains_key(ENV_READ) || env.contains_key(&unknown_key(&self.name)) {
            return None;
        }
        // A default on this machine, like `localhost:80`, does not tell the service.
        let is_replaced =
            self.default_in_code().is_some() && env.contains_key(&stand_in_key(&self.name));
        match env.get(&key(&self.name)).filter(|_| !is_replaced) {
            Some((_, Expr::Literal(value))) => Some(value.clone()),
            _ => self.default.clone(),
        }
    }

    /// `value`, or the default in the code where no deployment was read. Code that several
    /// services can run has none.
    pub fn known_value(&self, env: &HashMap<String, (Option<String>, Expr)>) -> Option<String> {
        match env.contains_key(ENV_READ) || env.contains_key(ENV_SHARED) {
            true => self.value(env),
            false => self.default_in_code(),
        }
    }

    /// Not a loopback address: it stands for another service, but does not name it.
    pub(crate) fn default_in_code(&self) -> Option<String> {
        let default = self.default.as_ref();
        default
            .filter(|text| !text.is_empty() && !is_loopback(text))
            .cloned()
    }
}

/// Environment key of a deployed value.
pub fn key(name: &str) -> String {
    format!("{VALUE_PREFIX}{name}")
}

/// Environment key that marks a value that a default in the code replaces.
pub fn stand_in_key(name: &str) -> String {
    format!("{STAND_IN_PREFIX}{name}")
}

/// Environment key that marks a variable set to an unknown value.
pub fn unknown_key(name: &str) -> String {
    format!("{UNKNOWN_PREFIX}{name}")
}

/// What the deployment sets the first of `variables` to that it sets, `Some(None)` if that is not
/// known, also for a flag: as a text it would be true in a condition. A loopback address, as in
/// the sample settings of a developer, counts as not set: it names no other service. So does a
/// value of an example file if there is a `default` that tells the service. Case does not matter.
// ponytail: finds names in mixed case only as written; compare with all of `env` if that occurs.
pub fn deployed<'e>(
    env: &'e HashMap<String, (Option<String>, Expr)>,
    variables: &[impl AsRef<str>],
    default: Option<&(Option<String>, Expr)>,
) -> Option<Option<&'e str>> {
    let tells =
        matches!(default, Some((_, Expr::Literal(text))) if !text.is_empty() && !is_loopback(text));
    let is_replaced = |name: &str| tells && env.contains_key(&stand_in_key(name));
    let of_name = |name: &str| match env.get(&key(name)).filter(|_| !is_replaced(name)) {
        Some((_, Expr::Literal(value))) => Some(Some(value.as_str()).filter(|v| !is_flag_text(v))),
        _ => env.contains_key(&unknown_key(name)).then_some(None),
    };
    env.get(ENV_READ)?;
    let found = variables.iter().map(AsRef::as_ref).find_map(|name| {
        of_name(name)
            .or_else(|| of_name(&name.to_uppercase()))
            .or_else(|| of_name(&name.to_lowercase()))
    });
    found.filter(|value| !value.is_some_and(is_loopback))
}

/// `http://localhost:81`, `127.0.0.1:81` or `localhost`.
pub(crate) fn is_loopback(address: &str) -> bool {
    let (_, host) = address.split_once("://").unwrap_or(("", address));
    is_reflexive(&format!("http://{host}"), &[], &[])
}

/// Environment key of the variables that give the attribute `field` its value, one per line.
pub fn field_key(field: &str) -> String {
    format!("{FIELD_PREFIX}{field}")
}

/// The attribute of a `field_key`.
pub fn field_of_key(key: &str) -> Option<&str> {
    key.strip_prefix(FIELD_PREFIX)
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
    fn first_deployed_variable_in_any_case() {
        let entry = |key: String, value: &str| (key, (None, Expr::Literal(value.to_string())));
        let mut env = HashMap::from([
            entry(key("BASE"), "b"),
            entry(key("base"), "exact"),
            entry(key("FLAG"), "False"),
            entry(key("SAMPLE"), "http://localhost:81/x"),
            entry(key("HOST"), "127.0.0.1"),
            entry(unknown_key("SECRET"), ""),
        ]);
        let deployed = |env: &_, names: &[&str]| {
            super::deployed(env, names, None).map(|value| value.map(str::to_string))
        };
        assert_eq!(deployed(&env, &["BASE"]), None);
        env.extend([entry(ENV_READ.to_string(), "")]);
        assert_eq!(deployed(&env, &["base"]), Some(Some("exact".to_string())));
        assert_eq!(
            deployed(&env, &["other", "Base"]),
            Some(Some("b".to_string()))
        );
        assert_eq!(deployed(&env, &["secret", "base"]), Some(None));
        assert_eq!(deployed(&env, &["flag"]), Some(None));
        assert_eq!(deployed(&env, &["sample"]), None);
        assert_eq!(deployed(&env, &["host"]), None);
        assert_eq!(deployed(&env, &["other"]), None);
        env.remove(&key("base"));
        env.extend([entry(stand_in_key("BASE"), "")]);
        let default = |text: &str| Some((None, Expr::Literal(text.to_string())));
        let with = |text| super::deployed(&env, &["Base"], default(text).as_ref());
        assert_eq!(with("http://a"), None);
        assert_eq!(with("http://localhost:81"), Some(Some("b")));
        assert_eq!(deployed(&env, &["Base"]), Some(Some("b".to_string())));
    }
}
