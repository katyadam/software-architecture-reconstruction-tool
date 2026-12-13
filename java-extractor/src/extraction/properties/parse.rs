//! `.properties` and YAML files -> flat dotted keys.

use models::placeholders::Properties;
use serde::Deserialize;
use serde_yaml::Value;

/// `key=value` / `key: value` / `key value` lines; comments and continuations skipped.
pub fn properties_file(text: &str) -> Properties {
    let mut out = Properties::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        let Some(at) = line.find(['=', ':', ' ', '\t']) else {
            continue;
        };
        let key = line[..at].trim();
        let value = line[at + 1..]
            .trim_start_matches([' ', '\t', '=', ':'])
            .trim();
        if !key.is_empty() {
            out.insert(key.to_string(), value.to_string());
        }
    }
    out
}

/// Every document of a YAML file, flattened; later documents override earlier ones.
/// A file that does not parse gives what parsed before the error.
pub fn yaml_file(text: &str) -> Properties {
    let mut out = Properties::new();
    for doc in serde_yaml::Deserializer::from_str(text) {
        let Ok(value) = Value::deserialize(doc) else {
            break;
        };
        flatten("", &value, &mut out);
    }
    out
}

fn flatten(prefix: &str, value: &Value, out: &mut Properties) {
    match value {
        Value::Mapping(map) => {
            for (k, v) in map {
                let Some(k) = scalar(k) else { continue };
                let key = match prefix {
                    "" => k,
                    _ => format!("{prefix}.{k}"),
                };
                flatten(&key, v, out);
            }
        }
        Value::Sequence(items) => {
            for (i, v) in items.iter().enumerate() {
                flatten(&format!("{prefix}[{i}]"), v, out);
            }
        }
        Value::Tagged(tagged) => flatten(prefix, &tagged.value, out),
        other => {
            if let Some(s) = scalar(other).filter(|_| !prefix.is_empty()) {
                out.insert(prefix.to_string(), s);
            }
        }
    }
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_lines() {
        let p = properties_file("# c\ntopic.name.order=t_order\na.b : x y\n\nflag\n");
        assert_eq!(p["topic.name.order"], "t_order");
        assert_eq!(p["a.b"], "x y");
        assert!(!p.contains_key("flag"));
    }

    #[test]
    fn yaml_flattened() {
        let y = "topic:\n  name:\n    order: t_order\nport: 8080\nlist:\n  - a\n---\nport: 9090\n";
        let p = yaml_file(y);
        assert_eq!(p["topic.name.order"], "t_order");
        assert_eq!(p["port"], "9090");
        assert_eq!(p["list[0]"], "a");
    }

    #[test]
    fn broken_yaml_is_empty() {
        assert!(yaml_file("a: [unclosed").is_empty());
    }
}
