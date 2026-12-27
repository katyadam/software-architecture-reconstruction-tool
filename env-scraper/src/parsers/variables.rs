//! Variables in the values of one env file: `$H`, `${H}` and `${H:-default}`.

use std::collections::{HashMap, HashSet};

use models::interaction_kind::{host_of, is_reflexive};
use models::placeholders::{OPEN, closing, names_secret, without_secrets};

use super::EnvEntry;
use crate::discovery::OPEN_PRIORITY;

/// Bounds values that repeat each other.
const MAX_LENGTH: usize = 4096;

/// What is known about the file while the value of `name` is read.
struct Scope<'a> {
    name: &'a str,
    known: &'a HashMap<String, String>,
    /// Defined in the file, but not known yet.
    pending: &'a HashSet<String>,
}

/// Fills in what the other `entries` of the file say, in any order. A value that stays open is
/// kept as written, with a lower priority. `is_literal`: in single quotes.
pub fn expand_all(entries: &mut [EnvEntry], is_literal: &[bool]) {
    let mut known = HashMap::new();
    let mut open: Vec<usize> = (0..entries.len()).collect();
    let mut before = usize::MAX;
    while open.len() < before {
        before = open.len();
        let pending = open.iter().map(|at| entries[*at].name.clone()).collect();
        open.retain(|&at| {
            let EnvEntry { name, value, .. } = &mut entries[at];
            let scope = Scope {
                name,
                known: &known,
                pending: &pending,
            };
            let expanded = match is_literal[at] {
                true => Some(value.clone()).filter(|v| !v.contains(OPEN)),
                false => scope.value(value),
            };
            let Some(expanded) = expanded else {
                return true;
            };
            *value = expanded;
            if !value.is_empty() {
                known.entry(name.clone()).or_insert_with(|| value.clone());
            }
            false
        });
    }
    for at in open {
        entries[at].priority = entries[at].priority.min(OPEN_PRIORITY);
    }
}

/// Does `value` have a variable with no default?
pub fn is_open(value: &str) -> bool {
    let scope = Scope {
        name: "",
        known: &HashMap::new(),
        pending: &HashSet::new(),
    };
    scope.value(value).is_none()
}

impl Scope<'_> {
    /// `None` if a variable stays open. What is filled in brings no user information of a URL.
    fn value(&self, text: &str) -> Option<String> {
        if !text.contains('$') {
            return Some(text.to_string());
        }
        let value = self
            .expand(text)
            .or_else(|| self.expand(&without_secrets(text)))?;
        Some(match value == text {
            true => value,
            false => without_secrets(&value),
        })
    }

    fn expand(&self, text: &str) -> Option<String> {
        let mut out = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once('$') {
            out.push_str(before);
            let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
            let (body, tail) = match after.chars().next() {
                Some('{') => {
                    let body = &after[1..];
                    let end = closing(body)?;
                    (&body[..end], &body[end + 1..])
                }
                Some('(') => return None,
                Some(c) if is_name(c) && !c.is_ascii_digit() => {
                    after.split_at(after.find(|c| !is_name(c)).unwrap_or(after.len()))
                }
                // `$$` and `5$`.
                next => {
                    let escaped = usize::from(next == Some('$'));
                    out.push_str(&"$$"[..=escaped]);
                    rest = &after[escaped..];
                    continue;
                }
            };
            let (name, default) = body.split_at(body.find(|c| !is_name(c)).unwrap_or(body.len()));
            match self.variable(name, default) {
                Some(value) => out.push_str(&value),
                // The host is what tells the service.
                None if is_port(&out, tail) => {
                    out.push_str(&rest[before.len()..rest.len() - tail.len()]);
                }
                None => return None,
            }
            rest = tail;
        }
        out.push_str(rest);
        (out.len() <= MAX_LENGTH).then_some(out)
    }

    /// `default` with its operator: `:-x` or `-x`.
    fn variable(&self, name: &str, default: &str) -> Option<String> {
        if names_secret(name) || name != self.name && self.pending.contains(name) {
            return None;
        }
        let default = || default.strip_prefix(':').unwrap_or(default);
        match self.known.get(name) {
            Some(value) => Some(value.clone()),
            None => self.expand(default().strip_prefix('-')?),
        }
    }
}

/// Is what stands between `before` and `after` the port of a host other than this one?
fn is_port(before: &str, after: &str) -> bool {
    before.ends_with(':')
        && (after.is_empty() || after.starts_with('/'))
        && !host_of(before).is_empty()
        && !is_reflexive(before, &[], &[])
}

#[cfg(test)]
mod tests {
    use crate::discovery::OPEN_PRIORITY;
    use crate::parsers::parse_from_memory;

    /// The value of `U`, `Err` if it is open.
    fn read(text: &str) -> Result<String, String> {
        let entries = parse_from_memory(&[(".env", text)]);
        let entry = entries.into_iter().find(|e| e.name == "U").unwrap();
        match entry.priority == OPEN_PRIORITY {
            true => Err(entry.value),
            false => Ok(entry.value),
        }
    }

    #[test]
    fn variables_of_the_file_are_filled_in() {
        for (text, value) in [
            ("H=b\nU=http://${H}:80", "http://b:80"),
            ("U=http://$H:80\nH=b", "http://b:80"),
            ("U=http://${H:-b}:80", "http://b:80"),
            ("H=\nU=http://${H-b}:80", "http://b:80"),
            ("H=c\nU=http://${H:-b}:80", "http://c:80"),
            ("U=${H:-${G:-b}}", "b"),
            ("H=${H:-b}\nG=$H\nU=\"${G}\"", "b"),
            ("U=pa$$word", "pa$$word"),
            ("U=5$", "5$"),
            ("U='a$H'\nH=b", "a$H"),
            ("U=http://b:${PORT}/x", "http://b:${PORT}/x"),
            ("PASSWORD=x\nU=http://me:${PASSWORD}@b:80", "http://b:80"),
            ("ME=me:x\nU=http://$ME@b:80", "http://b:80"),
        ] {
            assert_eq!(read(text), Ok(value.to_string()), "{text}");
        }
    }

    #[test]
    fn open_values_stay_as_written() {
        for value in [
            "http://${H}",
            "http://${H}:${P}",
            "$U",
            "$A",
            "${A:-b}",
            "$(hostname)",
            "${H:?no}",
            "${H",
            "$S_TOKEN",
            "http://localhost:${PORT}",
            "'http://${B}'",
        ] {
            let text = format!("A=$C\nC=$A\nB=b\nS_TOKEN=x\nU={value}");
            let value = value.trim_matches('\'').to_string();
            assert_eq!(read(&text), Err(value), "{text}");
        }
    }

    #[test]
    fn values_that_repeat_each_other_stay_small() {
        let mut text = "V0=0123456789\n".to_string();
        for at in 1..60 {
            text += &format!("V{at}=$V{0}$V{0}\n", at - 1);
        }
        assert_eq!(read(&(text + "U=$V59")), Err("$V59".to_string()));
    }
}
