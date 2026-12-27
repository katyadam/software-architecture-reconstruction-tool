//! Variables in the values of one env file: `$H`, `${H}` and `${H:-default}`.

use std::collections::HashMap;

use models::interaction_kind::{host_of, is_reflexive};
use models::placeholders::{OPEN, closing, names_secret, without_secrets};

use super::EnvEntry;
use crate::discovery::OPEN_PRIORITY;

/// Bounds values that repeat each other, and nested defaults.
const MAX_LENGTH: usize = 4096;

/// Fills in what the other `entries` of the file say, in any order. A value that stays open is
/// kept as written, with a lower priority. `is_literal`: in single quotes.
pub fn expand_all(entries: &mut [EnvEntry], is_literal: &[bool]) {
    // `None` while a variable in the value is open.
    let mut known: HashMap<_, _> = entries.iter().map(|e| (e.name.clone(), None)).collect();
    let mut open: Vec<usize> = (0..entries.len()).collect();
    let mut before = usize::MAX;
    while open.len() < before {
        before = open.len();
        open.retain(|&at| {
            // As in a shell, the last value of a name counts.
            let is_last = entries[at + 1..].iter().all(|e| e.name != entries[at].name);
            let EnvEntry { name, value, .. } = &mut entries[at];
            let expanded = match value.contains('$') {
                true if value.len() > MAX_LENGTH => None,
                true if is_literal[at] => Some(value.clone()).filter(|v| !v.contains(OPEN)),
                // User information of a URL may be secret.
                true => expand(&without_secrets(value), name, &known).map(|v| without_secrets(&v)),
                false => Some(value.clone()),
            };
            let Some(expanded) = expanded.filter(|value| !lacks_host(value)) else {
                return true;
            };
            if is_last {
                known.insert(name.clone(), Some(expanded.clone()));
            }
            *value = expanded;
            false
        });
    }
    for at in open {
        entries[at].priority = entries[at].priority.min(OPEN_PRIORITY);
    }
}

/// `text` in the value of `own`. `None` if a variable stays open.
fn expand(text: &str, own: &str, known: &HashMap<String, Option<String>>) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('$') {
        out.push_str(before);
        let variable = variable_at(after).filter(|_| !before.ends_with('\\'));
        let Some((name, default, tail)) = variable else {
            // `$$`, `5$` and `\$`.
            let end = usize::from(after.starts_with('$'));
            out.push_str(&"$$"[..=end]);
            rest = &after[end..];
            continue;
        };
        // `:-x` or `-x`; `?x` only says that there must be a value.
        let operator = default.strip_prefix(':').unwrap_or(default);
        let counts =
            |v: &str| default.is_empty() || !v.is_empty() && operator.starts_with(['-', '?']);
        let value = match known.get(name) {
            _ if names_secret(name) => None,
            Some(None) if name != own => None,
            Some(Some(value)) if counts(value) => Some(value.clone()),
            _ => (operator.strip_prefix('-')).and_then(|text| expand(text, own, known)),
        };
        match value {
            Some(value) => out.push_str(&value),
            // The host is what tells the service.
            None if is_port(&out, name, tail) => {
                out.push_str(&rest[before.len()..rest.len() - tail.len()])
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

/// `http://`, `http://:80` or `http:///x`: an empty variable stood there.
fn lacks_host(value: &str) -> bool {
    value.ends_with("://") || value.contains("://:") || value.contains(":///")
}

/// Is the variable `name` between `before` and `after` the port of a host other than this one?
fn is_port(before: &str, name: &str, after: &str) -> bool {
    let url = format!("http://{}", before.rsplit("://").next().unwrap_or(before));
    before.ends_with(':')
        && (before.contains("://") || name.contains("PORT"))
        && (after.is_empty() || after.starts_with(['/', ',']))
        && !host_of(&url).is_empty()
        && !is_reflexive(&url, &[], &[])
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
            ("U=http://b/\\$meta", "http://b/\\$meta"),
            ("E=\nU=http://b:80$E/x", "http://b:80/x"),
            ("H=b # c\nU=http://$H:80", "http://b:80"),
            ("H=b\nU=${H:?no}", "b"),
            ("U=b:${PORT},c:${PORT}", "b:${PORT},c:${PORT}"),
            ("U=${S:-http://}b", "http://b"),
            ("H=a\nU=http://$H\nH=$B\nB=b", "http://b"),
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
            "orders:${ENV}",
            "${B#x}",
            "http://${E}:80",
            "http://${E}/x",
            "$S_TOKEN",
            "http://localhost:${PORT}",
            "'http://${B}'",
        ] {
            let text = format!("A=$C\nC=$A\nB=b\nE=\nS_TOKEN=x\nU={value}");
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
