//! Marks the hosts of REST calls that hold no name without a value. Go extraction writes such a
//! name as bare text: `env.example.com` for `env + ".example.com"`.

use std::collections::{BTreeSet, HashSet};

use models::{
    interaction_kind::host_of,
    ir::{language::Language, project::TypedFileRecord},
};
use rayon::prelude::*;
use statix::strings::strip_quotes;
use tree_sitter::Node;

use super::{
    parse_go_tree,
    shared::{node_text, operands, selector_name, walk_named},
};

/// What the code says about the hosts that are looked for.
#[derive(Default)]
struct Evidence {
    /// Hosts that stand as a whole in the URL of a string literal.
    in_urls: HashSet<String>,
    /// Hosts that are a whole string literal, which can also be a key: `"order.host"`.
    alone: HashSet<String>,
    /// Identifiers and names of environment variables.
    names: HashSet<String>,
}

/// Ends each literal host with a dot, the full form of a DNS name: `http://api.example.com.:80/items`.
/// `read` gives a file's text; if one is missing, no host counts as literal.
pub(super) fn mark(files: &mut [TypedFileRecord], read: impl Fn(&str) -> Option<String> + Sync) {
    let go = || files.iter().filter(|file| file.language == Language::Go);
    let calls = go().flat_map(|file| &file.raw_restcalls);
    let hosts: BTreeSet<String> = calls
        .map(|call| host_of(&call.target_uri))
        .filter(|host| can_hold_a_name(host))
        .map(String::from)
        .collect();
    if hosts.is_empty() {
        return;
    }
    let paths: Vec<&str> = go().map(|file| file.file_path.as_str()).collect();
    let evidence: Option<Vec<Evidence>> = paths
        .par_iter()
        .map(|path| Some(evidence(&read(path)?, &hosts)))
        .collect();
    let evidence = evidence.unwrap_or_default();
    let is_name = |text: &str| evidence.iter().any(|e| e.names.contains(text));
    let is_literal = |host: &str| {
        let in_url = evidence.iter().any(|e| e.in_urls.contains(host));
        let alone = evidence.iter().any(|e| e.alone.contains(host));
        !evidence.is_empty()
            && !is_name(host)
            && (in_url || alone && !host.split('.').all(is_name) || !host.split('.').any(is_name))
    };
    let literal: HashSet<&String> = hosts.iter().filter(|host| is_literal(host)).collect();
    let go = files.iter_mut().filter(|f| f.language == Language::Go);
    for call in go.flat_map(|file| &mut file.raw_restcalls) {
        let host = host_of(&call.target_uri).to_string();
        if hosts.contains(&host) {
            call.item.target_uri = with_mark(&call.target_uri, &host, literal.contains(&host));
        }
    }
}

/// Only for such a host the matcher needs to know. An IP address holds no name, a value is missing
/// in `.example.com`, and the matcher reads `<service>.<namespace>.svc` without the mark.
fn can_hold_a_name(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    let is_ip = labels.iter().all(|label| label.parse::<u8>().is_ok());
    let is_dns = |c: char| c.is_alphanumeric() && !c.is_uppercase() || matches!(c, '-' | '_' | '.');
    let is_whole = labels.len() > 1 && !labels.contains(&"");
    is_whole && !is_ip && labels.get(2) != Some(&"svc") && host.chars().all(is_dns)
}

/// `uri` with a dot behind its `host` if it `is_literal`, else without one.
fn with_mark(uri: &str, host: &str, is_literal: bool) -> String {
    let Some((before, after)) = uri.split_once(host) else {
        return uri.to_string();
    };
    let after = after.strip_prefix('.').unwrap_or(after);
    let dot = if is_literal { "." } else { "" };
    format!("{before}{host}{dot}{after}")
}

fn evidence(code: &str, hosts: &BTreeSet<String>) -> Evidence {
    let mut found = Evidence::default();
    let mut labels = hosts.iter().flat_map(|host| host.split('.'));
    // A text without a label has neither a host nor a name.
    if !labels.any(|label| code.contains(label)) {
        return found;
    }
    let Ok(tree) = parse_go_tree(code) else {
        return found;
    };
    walk_named(tree.root_node(), &mut |node| match node.kind() {
        "interpreted_string_literal" | "raw_string_literal" => {
            let text = node_text(node, code).trim_matches(['"', '`']);
            let in_url = hosts.iter().filter(|host| stands_in_url(host, text));
            found.in_urls.extend(in_url.cloned());
            let alone = hosts.iter().filter(|host| starts_with(text, host));
            found.alone.extend(alone.cloned());
        }
        "call_expression" => found.names.extend(environment_name(node, code)),
        kind if kind.ends_with("identifier") => {
            found.names.insert(node_text(node, code).to_string());
        }
        _ => {}
    });
    found
}

/// Does `host` stand in a URL of `text` as a whole?
fn stands_in_url(host: &str, text: &str) -> bool {
    text.split("//").skip(1).any(|url| starts_with(url, host))
}

/// Does `text` start with the whole `host`?
fn starts_with(text: &str, host: &str) -> bool {
    text.strip_prefix(host).is_some_and(|after| {
        let after = after.strip_prefix('.').unwrap_or(after);
        after.is_empty() || after.starts_with(['/', ':', '?'])
    })
}

/// `HOST` of `os.Getenv("HOST")` and of helpers such as `getEnv("HOST", "beta")`.
fn environment_name(call: Node, code: &str) -> Option<String> {
    let function = selector_name(call.child_by_field_name("function")?, code)?;
    let name = *operands(call.child_by_field_name("arguments")?).first()?;
    let is_read = function.to_ascii_lowercase().contains("env");
    is_read.then(|| strip_quotes(node_text(name, code)).to_string())
}

#[cfg(test)]
mod tests {
    use super::mark;
    use crate::extraction::{extract_syntactic, identify};

    /// The target of the only call of a file with `top` that calls `url` after `body`.
    fn target(top: &str, body: &str, url: &str) -> String {
        let code = format!(
            "package main\n\nimport (\n\t\"fmt\"\n\t\"net/http\"\n\t\"os\"\n)\n\n{top}\n\nfunc load(env string, c conf) {{\n\t{body}\n\thttp.Get({url})\n}}\n"
        );
        let mut files = vec![extract_syntactic(&code, "main.go").unwrap().into()];
        files.iter_mut().for_each(identify);
        mark(&mut files, |_| Some(code.clone()));
        files[0].raw_restcalls.remove(0).item.target_uri
    }

    #[test]
    fn host_in_a_literal() {
        let named = "api, beta := 1, 2\n\tfmt.Println(api, beta)";
        for body in ["", named] {
            for (url, marked) in [
                (
                    r#""http://api.example.com/items""#,
                    "http://api.example.com./items",
                ),
                (
                    r#""https://beta.shop:80/items""#,
                    "https://beta.shop.:80/items",
                ),
                (r#""http://beta.shop.?of=1""#, "http://beta.shop.?of=1"),
                (
                    r#"fmt.Sprintf("http://api.example.com:%s/items", env)"#,
                    "http://api.example.com.:env/items",
                ),
            ] {
                assert_eq!(target("", body, url), marked, "{body}");
            }
        }
        let host = "api := \"api.example.com\"";
        let url = r#""http://" + api + "/items""#;
        assert_eq!(target("", host, url), "http://api.example.com./items");
    }

    #[test]
    fn host_of_known_parts() {
        let url = r#"fmt.Sprintf("http://%s.example.com/items", p)"#;
        let marked = "http://prod.example.com./items";
        assert_eq!(target("", "p := \"prod\"", url), marked);
        // One of the parts is a name in the code, but no comment.
        let comment = "p := \"prod\" // prod, com";
        assert_eq!(target("", comment, url), marked);
        for top in [
            "var prod = 1",
            "type conf struct { example string }",
            "var p2 = os.Getenv(\"prod\")",
            "var p2 = getEnv(\"prod\", \"\")",
        ] {
            let bare = "http://prod.example.com/items";
            assert_eq!(target(top, "p := \"prod\"", url), bare, "{top}");
        }
    }

    #[test]
    fn host_with_a_name_without_a_value() {
        for (url, bare) in [
            (
                r#"fmt.Sprintf("http://%s.example.com/items", env)"#,
                "http://env.example.com/items",
            ),
            (
                r#"fmt.Sprintf("http://%s/items", c.net)"#,
                "http://c.net/items",
            ),
            (
                r#""http://" + os.Getenv("region") + ".example.com/items""#,
                "http://region.example.com/items",
            ),
            (
                r#""http://" + os.Getenv("beta.shop") + "/items""#,
                "http://beta.shop/items",
            ),
            (
                r#""http://" + "" + ".example.com/items""#,
                "http://.example.com/items",
            ),
            // A dot of the code itself is no mark.
            (
                r#""http://" + env + ".example.com./items""#,
                "http://env.example.com/items",
            ),
        ] {
            assert_eq!(target("", "", url), bare);
        }
        // The text of a field is also a key.
        let top = "type conf struct { net string }\nvar p2 = viper.GetString(\"c.net\")";
        let url = r#"fmt.Sprintf("http://%s/items", c.net)"#;
        assert_eq!(target(top, "", url), "http://c.net/items");
    }

    #[test]
    fn host_that_needs_no_mark() {
        for host in [
            "beta:80",
            "10.0.0.5:80",
            "beta.shop.svc",
            "beta.shop.svc.cluster.local",
        ] {
            let url = format!("http://{host}/items");
            assert_eq!(target("", "", &format!("\"{url}\"")), url);
        }
    }
}
