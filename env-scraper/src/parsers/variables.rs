//! Variables in the values of one env file: `$H`, `${H}` and `${H:-default}`.

use std::collections::HashMap;

use models::interaction_kind::{host_of, is_reflexive};
use models::placeholders::{OPEN, closing, names_secret, without_secrets};

use super::EnvEntry;
use crate::discovery::OPEN_PRIORITY;

/// Bounds values that repeat each other.
const MAX_LENGTH: usize = 4096;

/// Values of the file, `None` while a variable in them is open. Empty ones are left out.
type Known = HashMap<String, Option<String>>;

/// Fills in what the other `entries` of the file say, in any order. A value that stays open is
/// kept as written, with a lower priority. `is_literal`: in single quotes.
pub fn expand_all(entries: &mut [EnvEntry], is_literal: &[bool]) {
    let mut known: Known = entries.iter().map(|e| (e.name.clone(), None)).collect();
    let mut open: Vec<usize> = (0..entries.len()).collect();
    let mut before = usize::MAX;
    while open.len() < before {
        before = open.len();
        open.retain(|&at| {
            let EnvEntry { name, value, .. } = &mut entries[at];
            let expanded = match value.contains('$') {
                true if is_literal[at] => Some(value.clone()).filter(|v| !v.contains(OPEN)),
                // User information of a URL may be secret.
                true => expand(&without_secrets(value), name, &known).map(|v| without_secrets(&v)),
                false => Some(value.clone()),
            };
            let is_open = expanded.is_none();
            if let Some(expanded) = expanded {
                *value = expanded;
                let of_name = known.entry(name.clone()).or_default();
                of_name.get_or_insert_with(|| value.clone());
                if value.is_empty() {
                    known.remove(name);
                }
            }
            is_open
        });
    }
    for at in open {
        entries[at].priority = entries[at].priority.min(OPEN_PRIORITY);
    }
}

/// `text` in the value of `own`. `None` if a variable stays open.
fn expand(text: &str, own: &str, known: &Known) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('$') {
        out.push_str(before);
        let Some((name, default, tail)) = variable_at(after) else {
            // `$$` and `5$`.
            let end = usize::from(after.starts_with('$'));
            out.push_str(&"$$"[..=end]);
            rest = &after[end..];
            continue;
        };
        let value = match known.get(name) {
            _ if names_secret(name) => None,
            Some(Some(value)) => Some(value.clone()),
            Some(None) if name != own => None,
            // `:-x` or `-x`.
            _ => (default
                .strip_prefix(':')
                .unwrap_or(default)
                .strip_prefix('-'))
            .and_then(|default| expand(default, own, known)),
        };
        match value {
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

/// Name, default and end of the variable whose `$` stands before `text`. A command, or a brace
/// that is not closed, has no name.
fn variable_at(text: &str) -> Option<(&str, &str, &str)> {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let split = |text: &str| text.find(|c| !is_name(c)).unwrap_or(text.len());
    let (body, tail) = match text.chars().next()? {
        '{' => closing(&text[1..]).map_or(("", ""), |end| (&text[1..=end], &text[end + 2..])),
        '(' => ("", ""),
        c if is_name(c) && !c.is_ascii_digit() => text.split_at(split(text)),
        _ => return None,
    };
    let (name, default) = body.split_at(split(body));
    Some((name, default, tail))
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
