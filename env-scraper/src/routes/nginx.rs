//! nginx `proxy_pass` routes; an `upstream` name resolves to its first `server`.

use std::collections::HashMap;

use models::{ConfigRoute, RouteTarget, TargetHint};

const FRAMEWORK: &str = "nginx";

const END: &str = ";";
/// Block open and close, kept on one line.
const BLOCK: (&str, &str) = ("{", "}");

/// One route per `proxy_pass`, with the enclosing `location` as path.
pub fn routes(path: &str, text: &str) -> Vec<ConfigRoute> {
    let directives = directives(text);
    let upstreams = upstreams(&directives);
    directives
        .iter()
        .filter(|d| d.name() == Some("proxy_pass"))
        .filter_map(|d| {
            Some(ConfigRoute {
                file_path: path.to_string(),
                owner_root: None,
                path: d.location.clone(),
                target_path: None,
                hint: TargetHint::None,
                framework: FRAMEWORK.to_string(),
                target: RouteTarget::Url(with_upstream(d.words.get(1)?, &upstreams)),
            })
        })
        .collect()
}

/// A statement ending in `;` or a block header ending in `{`.
struct Directive {
    words: Vec<String>,
    opens: bool,
    /// Name of the innermost enclosing block.
    parent: Option<String>,
    /// Argument of the innermost enclosing `location` block.
    location: Option<String>,
}

impl Directive {
    fn name(&self) -> Option<&str> {
        self.words.first().map(String::as_str)
    }
}

/// Directives in order; `blocks` holds (name, last word) of each open block.
fn directives(text: &str) -> Vec<Directive> {
    let mut out = Vec::new();
    let mut blocks: Vec<(String, Option<String>)> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    for token in tokens(text) {
        match token.as_str() {
            t if t == END || t == BLOCK.0 => {
                let words = std::mem::take(&mut words);
                let location = blocks.iter().rev().find(|(n, _)| n == "location");
                let d = Directive {
                    parent: blocks.last().map(|(n, _)| n.clone()),
                    location: location.and_then(|(_, arg)| arg.clone()),
                    opens: t == BLOCK.0,
                    words,
                };
                if d.opens {
                    blocks.push((
                        d.name().unwrap_or_default().to_string(),
                        d.words.last().cloned(),
                    ));
                }
                out.push(d);
            }
            t if t == BLOCK.1 => {
                blocks.pop();
            }
            _ => words.push(token),
        }
    }
    out
}

/// Words with `{`, `}` and `;` as tokens of their own; `#` comments dropped.
fn tokens(text: &str) -> Vec<String> {
    let spaced = |l: &str| {
        [END, BLOCK.0, BLOCK.1]
            .iter()
            .fold(l.to_string(), |acc, p| acc.replace(p, &format!(" {p} ")))
    };
    text.lines()
        .map(|l| spaced(l.split('#').next().unwrap_or_default()))
        .flat_map(|l| l.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        .collect()
}

/// Upstream name -> first `server` address inside it.
fn upstreams(directives: &[Directive]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut current: Option<String> = None;
    for d in directives {
        match (d.name(), d.opens) {
            (Some("upstream"), true) => current = d.words.get(1).cloned(),
            (Some("server"), false) if d.parent.as_deref() == Some("upstream") => {
                if let (Some(name), Some(addr)) = (&current, d.words.get(1)) {
                    out.entry(name.clone()).or_insert_with(|| addr.clone());
                }
            }
            _ => {}
        }
    }
    out
}

/// `http://backend/x` -> `http://gateway:8018/x` when `backend` is an upstream.
fn with_upstream(url: &str, upstreams: &HashMap<String, String>) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
    let host_end = rest.find(['/', ':']).unwrap_or(rest.len());
    match upstreams.get(&rest[..host_end]) {
        Some(server) => format!("{scheme}://{server}{}", &rest[host_end..]),
        None => url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONF: &str = "upstream backend {\n    server gateway:8018;\n}\nserver {\n  listen 80; # front\n  location / {\n    proxy_pass          http://backend;\n  }\n  location /x/ { proxy_pass http://other:9000/api; }\n  proxy_pass http://late;\n}\n";

    #[test]
    fn upstream_and_plain_targets() {
        let got = routes("proxy/default.conf", CONF);
        let targets: Vec<_> = got
            .iter()
            .map(|r| (r.path.clone(), r.target.clone()))
            .collect();
        assert_eq!(
            targets,
            vec![
                (
                    Some("/".into()),
                    RouteTarget::Url("http://gateway:8018".into())
                ),
                (
                    Some("/x/".into()),
                    RouteTarget::Url("http://other:9000/api".into())
                ),
                (None, RouteTarget::Url("http://late".into())),
            ]
        );
    }
}
