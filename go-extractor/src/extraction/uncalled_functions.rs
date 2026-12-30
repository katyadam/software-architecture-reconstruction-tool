//! Unexported functions and methods that no code can call. Only their package can name them, and
//! reflection cannot call them. What they send is no call and no message.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use models::MessageRole;
use models::ir::{language::Language, project::TypedFileRecord};
use tree_sitter::Node;

use super::shared::{node_text, walk_named};

/// Function -> the unexported names in it.
type Uses = HashMap<String, HashSet<String>>;
/// Package directory -> the names of its dead functions.
type Dead = HashMap<PathBuf, HashSet<String>>;
/// Key for the code that can run: what is no function, or one that others can call.
const RUN: &str = "";
/// Key for the names in directives. They can stand for a function of another package.
const LINKED: &str = "//";
/// The function gets another name, or code in another language calls it.
const DIRECTIVES: [&str; 4] = [
    "//go:linkname ",
    "//go:wasmexport ",
    "//go:export ",
    "//export ",
];

pub(super) fn uses(root: Node, code: &str) -> Uses {
    let mut uses = Uses::from([(RUN.to_string(), HashSet::new())]);
    if root.has_error() {
        // The tree can lack names.
        uses.insert(RUN.to_string(), words(code).collect());
    }
    let mut is_linked = false;
    for child in root.named_children(&mut root.walk()) {
        if child.kind() == "comment" {
            let text = node_text(child, code);
            if DIRECTIVES.iter().any(|d| text.starts_with(d)) {
                is_linked = true;
                let linked = uses.entry(LINKED.to_string()).or_default();
                linked.extend(words(text));
            }
            continue;
        }
        let is_function = matches!(child.kind(), "function_declaration" | "method_declaration");
        let declared = child.child_by_field_name("name").filter(|_| is_function);
        let name = declared.map_or(RUN, |name| node_text(name, code));
        let can_run = std::mem::take(&mut is_linked) || matches!(name, "main" | "init");
        // Of two methods with one name, a call does not tell which one it runs.
        let is_own = !can_run && is_unexported(name) && !uses.contains_key(name);
        let names = uses.entry(if is_own { name } else { RUN }.to_string());
        let names = names.or_default();
        walk_named(child, &mut |node| {
            let text = node_text(node, code);
            let is_name = node.kind().ends_with("identifier") && is_unexported(text);
            if is_name && !(is_own && Some(node) == declared) && !names.contains(text) {
                names.insert(text.to_string());
            }
        });
    }
    uses
}

fn is_unexported(name: &str) -> bool {
    !name.starts_with(char::is_uppercase)
}

fn words(text: &str) -> impl Iterator<Item = String> {
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
    words.filter(|w| !w.is_empty()).map(str::to_string)
}

/// Removes the calls that dead functions make of other functions: their arguments are no values
/// that a message or a URL can have. A dead function that a dead one calls keeps the values of
/// what it registers.
pub(super) fn drop_calls(files: &mut [TypedFileRecord], dead: &Dead) {
    let go = files.iter().filter(|f| f.language == Language::Go);
    let declared = go.flat_map(|file| &file.callables);
    let declared: HashSet<String> = declared.map(|c| c.metadata.name.clone()).collect();
    for (file, names, hashes) in files_with(files, dead) {
        file.call_statements.retain(|call| {
            let (call, hash) = (&call.metadata, &call.metadata.enclosing_function_hash);
            let name = call.function_name.rsplit('.').next().unwrap_or_default();
            !hash.as_ref().is_some_and(|hash| hashes.contains(hash))
                || names.contains(name)
                || !declared.contains(name)
        });
    }
}

/// Removes what dead functions send. What they receive or register stays.
pub(super) fn drop_sends(files: &mut [TypedFileRecord], dead: &Dead) {
    for (file, _, hashes) in files_with(files, dead) {
        file.raw_restcalls
            .retain(|call| !hashes.contains(&call.function_hash));
        file.raw_message_edges.retain(|edge| {
            edge.role != MessageRole::Producer || !hashes.contains(&edge.function_hash)
        });
    }
}

/// The files of packages with dead functions, with the names and the hashes of these.
fn files_with<'a>(
    files: &'a mut [TypedFileRecord],
    dead: &'a Dead,
) -> impl Iterator<
    Item = (
        &'a mut TypedFileRecord,
        &'a HashSet<String>,
        HashSet<String>,
    ),
> {
    let go = files.iter_mut().filter(|f| f.language == Language::Go);
    go.filter_map(|file| {
        let names = dead.get(directory(&file.file_path))?;
        let functions = file.callables.iter().map(|c| &c.metadata);
        let functions = functions.filter(|c| names.contains(&c.name));
        let hashes = functions.map(|c| c.hash.clone()).collect();
        Some((file, names, hashes))
    })
}

pub(super) fn dead(files: &[TypedFileRecord]) -> Dead {
    let mut packages = BTreeMap::<&Path, Vec<&TypedFileRecord>>::new();
    let is_run = |f: &&TypedFileRecord| !f.file_path.ends_with("_test.go");
    let go = files.iter().filter(|f| f.language == Language::Go);
    for file in go.filter(is_run) {
        let package = packages.entry(directory(&file.file_path)).or_default();
        package.push(file);
    }
    let linked = files
        .iter()
        .filter_map(|f| f.declared_types.uses.get(LINKED));
    let linked: Vec<&str> = linked.flatten().map(String::as_str).collect();
    let dead = packages.into_iter().map(|(dir, files)| {
        let names = dead_in(dir, &files, &linked);
        (dir.to_path_buf(), names)
    });
    dead.filter(|(_, names)| !names.is_empty()).collect()
}

/// The functions of a package that no name in running code leads to.
fn dead_in(dir: &Path, files: &[&TypedFileRecord], linked: &[&str]) -> HashSet<String> {
    let mut uses = HashMap::<&str, Vec<&HashSet<String>>>::new();
    for (function, names) in files.iter().flat_map(|f| &f.declared_types.uses) {
        uses.entry(function).or_default().push(names);
    }
    uses.remove(LINKED);
    let unread = if uses.len() > 1 {
        unread(dir, files)
    } else {
        vec![]
    };
    let mut pending: Vec<&str> = unread.iter().map(String::as_str).collect();
    pending.extend(linked);
    // Those of two files with one name can run, as for two in one file.
    let several = uses.iter().filter(|(_, names)| names.len() > 1);
    pending.extend(several.map(|(function, _)| *function));
    pending.push(RUN);
    while let Some(name) = pending.pop() {
        let names = uses.remove(name).into_iter().flatten().flatten();
        pending.extend(names.map(String::as_str));
    }
    uses.into_keys().map(str::to_string).collect()
}

/// The words of the files of a package that are not extracted: generated, too large, or assembly.
fn unread(dir: &Path, files: &[&TypedFileRecord]) -> Vec<String> {
    let known = files.iter().map(|f| Path::new(&f.file_path).file_name());
    let known: HashSet<_> = known.collect();
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let paths = entries.map(|entry| entry.path()).filter(|path| {
        let is_code = path.extension().is_some_and(|e| e == "go" || e == "s");
        is_code
            && !known.contains(&path.file_name())
            && !path.to_string_lossy().ends_with("_test.go")
    });
    let texts = paths.filter_map(|path| std::fs::read(path).ok());
    texts
        .flat_map(|text| words(&String::from_utf8_lossy(&text)).collect::<Vec<_>>())
        .collect()
}

fn directory(file_path: &str) -> &Path {
    Path::new(file_path).parent().unwrap_or(Path::new(""))
}

#[cfg(test)]
mod tests {
    use crate::extraction::{extract_syntactic, identify, resolve_project_message_edges};

    const SEND: &str = "func send() { http.Get(\"http://beta/items\") }\n";

    /// The number of calls that the package of `files` sends.
    fn sent(files: &[(&str, &str)]) -> usize {
        let records = files.iter().map(|(path, body)| {
            let code = format!("package main\n\nimport \"net/http\"\n\n{body}\n");
            extract_syntactic(&code, path).expect("parses").into()
        });
        let mut files: Vec<_> = records.collect();
        files.iter_mut().for_each(identify);
        resolve_project_message_edges(&mut files);
        files.iter().map(|f| f.raw_restcalls.len()).sum()
    }

    #[test]
    fn functions_that_no_code_calls() {
        for other in [
            "",
            "// send()\nvar x = \"send\"",
            "func a() { send() }",
            "func a() { b() }\nfunc b() { send() }",
            "func a() { send(); b() }\nfunc b() { a() }",
            "func a() { send := 1; _ = send }",
        ] {
            assert_eq!(sent(&[("a/a.go", SEND), ("a/b.go", other)]), 0, "{other}");
        }
        assert_eq!(
            sent(&[("a/a.go", &SEND.replace("send() {", "send() { send();"))]),
            0
        );
        assert_eq!(sent(&[("a/a.go", &SEND.replace("send", "(t T) send"))]), 0);
        // Another package, and a test.
        for path in ["b/b.go", "a/a_test.go"] {
            assert_eq!(
                sent(&[("a/a.go", SEND), (path, "func main() { send() }")]),
                0
            );
        }
    }

    #[test]
    fn functions_that_code_can_call() {
        for other in [
            "func main() { send() }",
            "func init() { go send() }",
            "func Run() { defer send() }",
            "func main() { a() }\nfunc a() { b(); a() }\nfunc b() { send() }",
            "var x = send",
            "func main() { http.HandleFunc(\"/\", t.send) }",
            "type s interface { send() }",
            "type s struct { send int }",
            "func main() { use(T{send: 1}) }",
            "func (o O) send() {}",
            "//go:linkname other a.send\nfunc other()",
            "func main() { a[int]() }\nfunc a[T any]() { send() }",
            "func main() { x := := send }",
        ] {
            assert_eq!(sent(&[("a/a.go", SEND), ("a/b.go", other)]), 1, "{other}");
        }
        for name in ["Send", "main", "init"] {
            assert_eq!(sent(&[("a/a.go", &SEND.replace("send", name))]), 1);
        }
        assert_eq!(sent(&[("a/a.go", &format!("//export other\n{SEND}"))]), 1);
        let linked = "//go:linkname other example.com/a.send\nfunc other()";
        assert_eq!(sent(&[("a/a.go", SEND), ("b/b.go", linked)]), 1);
    }

    #[test]
    fn calls_and_receivers_of_dead_functions() {
        let code = "package main\n\nimport amqp \"github.com/streadway/amqp\"\n\n\
            func dead(ch *amqp.Channel) {\n\tPublish(ch, \"old\")\n\tbind(ch, \"q\")\n\tch.Publish(\"x\", \"k\", false, false, nil)\n}\n\n\
            func bind(ch *amqp.Channel, q string) { ch.QueueBind(q, \"k\", \"x\", false, nil) }\n\n\
            func Publish(ch *amqp.Channel, x string) {\n\tch.Publish(x, \"k\", false, false, nil)\n}\n";
        let mut files = vec![extract_syntactic(code, "main.go").expect("parses").into()];
        files.iter_mut().for_each(identify);
        resolve_project_message_edges(&mut files);
        let roles = files[0]
            .raw_message_edges
            .iter()
            .map(|e| format!("{:?}", e.role));
        assert_eq!(roles.collect::<Vec<_>>(), ["Binding", "Producer"]);
        let calls = files[0].call_statements.iter();
        let names = calls.map(|c| c.metadata.function_name.as_str());
        assert_eq!(
            names.collect::<Vec<_>>(),
            ["bind", "ch.QueueBind", "ch.Publish"]
        );
    }

    #[test]
    fn long_chains_end() {
        let chain = |first: &str| {
            let calls = (0..500).map(|i| format!("func f{i}() {{ f{}(); f0() }}\n", i + 1));
            format!(
                "{first}{}{SEND}",
                calls.collect::<String>().replace("f500", "send")
            )
        };
        assert_eq!(sent(&[("a/a.go", &chain(""))]), 0);
        assert_eq!(sent(&[("a/a.go", &chain("func main() { f0() }\n"))]), 1);
    }
}
