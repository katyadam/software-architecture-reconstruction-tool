//! The identity of a function: every extractor and parser takes it from here, so that calls,
//! endpoints and syntax trees of a function find each other.

use std::{cell::LazyCell, ops::Range};

use memchr::memmem;
use tree_sitter::Node;

use crate::strings::hash_text;

/// Bytes of a function that are searched first.
const HEADER: usize = 48;

/// The hash of the text of `function`. If functions in other places of the file have the same
/// text, a hash of the names around it follows, see [`models::Callable::has_text_of`].
///
/// Functions of equal text and names are one function, unless `region` gives the bytes around a
/// function that has all of these: then each has its number there.
pub(crate) fn hash_in_file(
    function: Node,
    code: &str,
    region: Option<fn(Node) -> Range<usize>>,
) -> String {
    let hash = hash_text(&code[function.byte_range()]);
    let mut others = twins(function, code, 0..code.len()).peekable();
    if others.peek().is_none() {
        return hash;
    }
    let names = names_around(function, code);
    let is_near = |twin: &Node| names_around(*twin, code) == names;
    let number = match region {
        Some(region) => {
            let before = region(function).start..function.start_byte();
            twins(function, code, before).filter(is_near).count()
        }
        None if others.all(|twin| is_near(&twin)) => return hash,
        None => 0,
    };
    let place = hash_text(&format!("{}#{number}", names.join(".")));
    format!("{hash}-{place}")
}

/// The other functions in the bytes `within` of the file that have the text of `function`.
// ponytail: a search per function; index the functions of a file once if huge files get slow.
fn twins<'t>(
    function: Node<'t>,
    code: &'t str,
    within: Range<usize>,
) -> impl Iterator<Item = Node<'t>> {
    let text = &code.as_bytes()[function.byte_range()];
    let root = LazyCell::new(move || std::iter::successors(Some(function), Node::parent).last());
    let (offset, within) = (within.start, &code.as_bytes()[within]);
    // The header is enough to rule out nearly all places.
    let starts = memmem::find_iter(within, &text[..text.len().min(HEADER)]);
    let starts = starts.filter(|start| within[*start..].starts_with(text));
    let others = starts.map(move |start| offset + start);
    let others = others.filter(move |start| *start != function.start_byte());
    others.filter_map(move |start| {
        let found = (*root)?.descendant_for_byte_range(start, start + text.len())?;
        let is_whole = found.byte_range().len() == text.len() && found.kind() == function.kind();
        is_whole.then_some(found)
    })
}

/// The names of the declarations around `node`, the inner ones first.
fn names_around<'c>(node: Node, code: &'c str) -> Vec<&'c str> {
    let around = std::iter::successors(node.parent(), Node::parent);
    let names = around.filter_map(|n| n.child_by_field_name("name"));
    names.map(|name| &code[name.byte_range()]).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use tree_sitter::{Language, Parser};

    use crate::{java, python, strings::hash_text};

    /// The hashes of all functions of `code`, in its order.
    fn hashes(code: &str, language: Language) -> Vec<String> {
        let mut parser = Parser::new();
        parser.set_language(&language).unwrap();
        let tree = parser.parse(code, None).unwrap();
        let mut pending = vec![tree.root_node()];
        let mut found = Vec::new();
        while let Some(node) = pending.pop() {
            match node.kind() {
                "method_declaration" => found.push(java::method_hash(node, code)),
                "function_definition" => found.push(python::function_hash(node, code)),
                _ => {}
            }
            let mut cursor = node.walk();
            let children: Vec<_> = node.named_children(&mut cursor).collect();
            pending.extend(children.into_iter().rev());
        }
        found
    }

    const LOAD: &str = "void load() { get(BASE); }";

    fn java(code: &str) -> Vec<String> {
        hashes(code, java::ts_language())
    }

    #[test]
    fn a_function_without_a_twin_has_the_hash_of_its_text() {
        for code in [
            format!("class A {{ {LOAD} }}"),
            format!("class A {{ {LOAD} }} /* class B {{ {LOAD} }} */"),
            format!("class A {{ {LOAD} public {LOAD} }}"),
        ] {
            assert_eq!(java(&code)[0], hash_text(LOAD), "{code}");
        }
    }

    #[test]
    fn equal_methods_have_the_names_around_them() {
        let [a, b] = ["A", "B"].map(|name| format!("class {name} {{ {LOAD} }}\n"));
        let hashes = java(&format!("{a}{b}"));
        assert_ne!(hashes[0], hashes[1]);
        assert!(hashes.iter().all(|hash| hash.starts_with(&hash_text(LOAD))));
        assert!(!hashes.contains(&hash_text(LOAD)));
        // Neither the order of the classes nor the lines before them count.
        let moved = java(&format!("// new\n\n{b}class C {{ }}\n{a}"));
        assert_eq!(moved, [hashes[1].clone(), hashes[0].clone()]);
    }

    #[test]
    fn equal_methods_of_anonymous_classes() {
        let run = "go(new Job() { public void run() { get(url); } });";
        let code = format!("class A {{ void a() {{ {run} {run} }} void b() {{ {run} }} }}");
        let hashes: HashSet<_> = java(&code).into_iter().collect();
        assert_eq!(hashes.len(), 5);
    }

    #[test]
    fn a_second_definition_in_python_is_the_same_function() {
        let load = "def load():\n        get(BASE)";
        let twice = format!("if A:\n    {load}\nelse:\n    {load}\n");
        let found = hashes(&twice, python::ts_language());
        assert_eq!(found, [hash_text(load), hash_text(load)]);
        let classes = format!("class A:\n    {load}\n\nclass B:\n    {load}\n");
        let found = hashes(&classes, python::ts_language());
        assert_ne!(found[0], found[1]);
    }
}
