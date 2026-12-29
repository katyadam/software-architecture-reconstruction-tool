//! Marks the base url of a REST call that has no value. Go extraction writes such an expression as
//! bare text, `c.base/items`, like the first word of a path. It becomes a hole, `{c.base}/items`,
//! so that the path decides.

use std::{collections::HashSet, path::Path};

use models::{
    ir::{language::Language, project::TypedFileRecord},
    path_words::shares_word,
};
use rayon::prelude::*;
use statix::strings::strip_quotes;
use tree_sitter::Node;

use super::{
    files::is_generated,
    literal_hosts::environment_name,
    parse_go_tree,
    shared::{is_addition, node_text, selector_name, walk_named},
};

/// Files for one thread: a few are read faster than threads start.
const MIN_FILES: usize = 64;
/// Longest literal that is found at the start of joined text. `v2 := v1 + v1` doubles a text at each
/// step, so not every start of it is looked up.
const MAX_START: usize = 100;

/// What the code says about the words of a URL.
#[derive(Default)]
struct Evidence {
    /// Identifiers.
    names: HashSet<String>,
    /// Environment variables: the text of a lookup is the name.
    variables: HashSet<String>,
    /// Words of string literals up to a verb: `api` and `/item-` of `"api/item-%s"`.
    words: HashSet<String>,
}

/// `read` gives a file's text; if one is missing, no base is marked.
pub(super) fn mark(files: &mut [TypedFileRecord], read: impl Fn(&str) -> Option<String> + Sync) {
    let go = || files.iter().filter(|file| file.language == Language::Go);
    let mut calls = go().flat_map(|file| &file.raw_restcalls);
    if !calls.any(|call| split_base(&call.target_uri).is_some()) {
        return;
    }
    // Nothing is taken from generated files, so they hold no part of a URL.
    let paths = go().map(|file| file.file_path.as_str());
    let paths: Vec<&str> = paths.filter(|p| !is_generated(Path::new(p))).collect();
    let evidence = paths
        .par_iter()
        .with_min_len(MIN_FILES)
        .map(|path| Some(evidence(&read(path)?)))
        .try_reduce(Evidence::default, |mut all, other| {
            all.names.extend(other.names);
            all.variables.extend(other.variables);
            all.words.extend(other.words);
            Some(all)
        });
    let Some(evidence) = evidence else {
        return;
    };
    let go = files.iter_mut().filter(|f| f.language == Language::Go);
    for call in go.flat_map(|file| &mut file.raw_restcalls) {
        if let Some(marked) = evidence.with_hole(&call.target_uri) {
            call.item.target_uri = marked;
        }
    }
}

impl Evidence {
    /// `{u}/items` for `u/items`. `None` if the base can be known, or no word of the path is.
    fn with_hole(&self, uri: &str) -> Option<String> {
        let (base, path) = split_base(uri)?;
        let is_known = |word: &str| self.is_literal("", word) || self.is_literal("/", word);
        let mut words = path.split(['?', '#']).next()?.split('/');
        let is_marked = !self.is_literal("", base)
            && words.any(|word| shares_word(word, word) && is_known(word));
        // The hole is one segment of the path.
        let base = base.replace(['/', '?', '#'], "_");
        is_marked.then(|| format!("{{{base}}}{path}"))
    }

    /// Can `text` after `before` come from a string literal? Else it is source text without a value:
    /// `c.base`, `base()`, or `uv` for `u + v`.
    fn is_literal(&self, before: &str, text: &str) -> bool {
        let has_word = |end: usize| self.words.contains(&format!("{before}{}", &text[..end]));
        let name = text.split(['(', '[']).next().unwrap_or_default();
        let is_name = name.split('.').all(|part| self.names.contains(part));
        let mut ends = text.char_indices().skip(1).take(MAX_START);
        !self.variables.contains(text)
            && (has_word(text.len()) || !is_name && ends.any(|(end, _)| has_word(end)))
    }
}

/// `c.base` and `/items` of `c.base/items`, if the target starts like a name of the code.
fn split_base(uri: &str) -> Option<(&str, &str)> {
    let uri = uri.trim_start_matches('*');
    let mut depth = 0i32;
    let end = uri.find(|c| {
        depth += i32::from(matches!(c, '(' | '[')) - i32::from(matches!(c, ')' | ']'));
        depth == 0 && matches!(c, '/' | '?' | '#')
    })?;
    let (base, path) = uri.split_at(end);
    let is_name = base.starts_with(|c: char| c.is_alphabetic() || c == '_');
    let is_url = base.ends_with(':') || base.contains("://");
    (is_name && !is_url && path.starts_with('/') && !base.contains(['{', '}']))
        .then_some((base, path))
}

fn evidence(code: &str) -> Evidence {
    let mut found = Evidence::default();
    let Ok(tree) = parse_go_tree(code) else {
        return found;
    };
    walk_named(tree.root_node(), &mut |node| match node.kind() {
        "interpreted_string_literal" | "raw_string_literal" => {
            let text = node_text(node, code).trim_matches(['"', '`']);
            if is_url_text(node, text, code) {
                for (index, word) in text.split(['/', '?', '#']).enumerate() {
                    let start = word.split('%').next().filter(|start| !start.is_empty());
                    let before = if index == 0 { "" } else { "/" };
                    let word = start.map(|start| format!("{before}{start}"));
                    found.words.extend(word);
                }
            }
        }
        "call_expression" => {
            let name = environment_name(node, code).filter(|(_, is_lookup)| *is_lookup);
            let name = name.map(|(name, _)| strip_quotes(node_text(name, code)));
            found.variables.extend(name.map(|name| name.to_string()));
        }
        kind if kind.ends_with("identifier") => {
            found.names.insert(node_text(node, code).to_string());
        }
        _ => {}
    });
    found
}

/// Can the literal `node` be a part of a URL? A single word is more often a key or a message.
fn is_url_text(node: Node, text: &str, code: &str) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        "import_spec" | "field_declaration" | "index_expression" => false,
        _ if text.contains(['/', '%']) => true,
        "binary_expression" => is_addition(parent, code),
        // Not the key of an entry.
        "literal_element" => {
            let in_entry = parent.parent().is_some_and(|p| p.kind() == "keyed_element");
            !in_entry || parent.next_named_sibling().is_none()
        }
        // Of the functions with a package or an object only these are evaluated.
        "argument_list" => parent.prev_named_sibling().is_some_and(|function| {
            let name = selector_name(function, code).unwrap_or_default();
            function.kind() == "identifier" || matches!(&*name, "Sprintf" | "TrimRight")
        }),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::mark;
    use crate::extraction::{extract_syntactic, identify};

    /// The target of the only call of a file with `top` that calls `url`.
    fn target(top: &str, url: &str) -> String {
        let code = format!(
            "package main\n\nimport (\n\t\"fmt\"\n\t\"net/http\"\n\t\"os\"\n)\n\ntype conf struct {{ base string; urls map[string]string }}\n{top}\n\nfunc load(u, id string, c conf) {{\n\thttp.Get({url})\n}}\n"
        );
        let mut files = vec![extract_syntactic(&code, "main.go").unwrap().into()];
        files.iter_mut().for_each(identify);
        mark(&mut files, |_| Some(code.clone()));
        files[0].raw_restcalls.remove(0).item.target_uri
    }

    #[test]
    fn base_without_a_value() {
        for (url, marked) in [
            (r#"u + "/items""#, "{u}/items"),
            (r#"*u + "/v1/items/" + id"#, "{u}/v1/items/id"),
            (
                r#"fmt.Sprintf("%s/items?of=%s", c.base, id)"#,
                "{c.base}/items?of=id",
            ),
            (r#"u + id + "/items""#, "{uid}/items"),
            (r#"os.Getenv("U") + "/items""#, "{U}/items"),
            (r#"c.urls["a/b"] + "/items""#, r#"{c.urls["a_b"]}/items"#),
            (r#"u + ":80/items""#, "{u:80}/items"),
        ] {
            assert_eq!(target("", url), marked);
        }
        // The name of a variable of the environment is no word of a path.
        let top = "const kind = \"ORDER\"\nvar needed = []string{\"ORDER_URL\"}";
        let url = r#"os.Getenv("ORDER_URL") + "/items""#;
        assert_eq!(target(top, url), "{ORDER_URL}/items");
        // The word is also a key, a message, a tag or a later word of a path.
        for top in [
            "var x = map[string]string{\"u\": \"1\"}",
            "var x = errors.New(\"u\")",
            "var x = c.urls[\"u\"]",
            "type t struct { p string `u` }",
            "const x = \"/u/a\"",
        ] {
            assert_eq!(target(top, r#"u + "/items""#), "{u}/items", "{top}");
        }
    }

    #[test]
    fn base_that_can_be_a_word_of_the_path() {
        for top in [
            "const x = \"u\"",
            "const x = \"u/a\"",
            "const x = \"u%s/a\"",
            "var x = []string{\"u\"}",
            "var x = map[string]string{\"a\": \"u\"}",
            "var x = fmt.Sprintf(\"%s\", \"u\")",
        ] {
            assert_eq!(target(top, r#"u + "/items""#), "u/items", "{top}");
        }
        for (url, bare) in [
            (r#""api/items""#, "api/items"),
            (r#""item-" + id + "/items""#, "item-id/items"),
            (r#""/items""#, "/items"),
            (r#""http://beta/items""#, "http://beta/items"),
        ] {
            assert_eq!(target("var api = 1", url), bare);
        }
    }

    #[test]
    fn path_without_a_known_word() {
        for (url, bare) in [
            ("u", "u"),
            ("u + id", "uid"),
            (r#"u + "?a=/items""#, "u?a=/items"),
            (r#"u + "/" + id"#, "u/id"),
            (r#"u + "/" + id + "?a=/i""#, "u/id?a=/i"),
            (
                r#"fmt.Sprintf("%s/v1/%s?a=items", u, id)"#,
                "u/v1/id?a=items",
            ),
        ] {
            assert_eq!(target("", url), bare);
        }
    }
}
