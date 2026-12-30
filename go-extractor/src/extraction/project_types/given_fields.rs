//! The base url of a request in a field: `c.base` of `http.Get(c.base + "/items")`. The function
//! is read again with each text that literals, assignments and constructors give the field.

use std::collections::{BTreeMap, BTreeSet};

use models::{ParsedCallStatement, Scope, interaction_kind::is_reflexive, placeholders::OPEN};
use tree_sitter::Node;

use super::{
    bindings::enclosing_declaration,
    project::{Place, Project},
    types::Struct,
};
use crate::extraction::{
    at,
    call_statements::collect_call_statements,
    client_receivers::verb,
    ir::callable_signature,
    package_constants::unknown_value,
    reverse_proxies::values::Unknown,
    shared::{operands, walk_named},
};

/// Most ways to make a struct that are told apart. With more its fields stay unknown.
const MAX_WAYS: usize = 64;
/// Behind the text of a field.
const END: char = '\u{1}';

/// Texts of fields such as `c.base`.
pub(super) type Texts = BTreeMap<String, String>;
/// A struct and some of its fields: `c.base` -> `base`.
pub(super) type Read<'a> = (Struct, BTreeMap<&'a str, &'a str>);
type Calls = Vec<ParsedCallStatement>;

impl<'a> Project<'a> {
    /// The calls of a file, with the values of fields in requests. `clients`: calls on a client.
    pub(in crate::extraction) fn with_given_fields(
        &'a self,
        file: usize,
        clients: &BTreeSet<(u32, u32)>,
    ) -> Option<Calls> {
        let own = &self.records[file].call_statements;
        let is_request = |call: &&ParsedCallStatement| {
            let name = &call.metadata.function_name;
            let verb = name.strip_prefix("http.").and_then(verb);
            verb.is_some() || name.contains(".NewRequest") || clients.contains(&at(call))
        };
        let file = self.source(file)?;
        let mut given = BTreeMap::<_, Calls>::new();
        for node in operands(file.tree.root_node()) {
            let function = Place { node, file };
            let inside = |c: &&ParsedCallStatement| node.byte_range().contains(&(at(c).0 as usize));
            let requests: Vec<_> = own.iter().filter(inside).filter(is_request).collect();
            for way in self.ways_to_run(function, &requests) {
                for call in statements(function, &way, &requests) {
                    let known = given.entry(at(&call)).or_default();
                    if !known.contains(&call) {
                        known.push(call);
                    }
                }
            }
        }
        // Once for all statements of the call.
        let with_given = |call: &ParsedCallStatement| {
            let given = given.get_mut(&at(call)).map(std::mem::take);
            given.unwrap_or_else(|| vec![call.clone()])
        };
        Some(own.iter().flat_map(with_given).collect())
    }

    /// The texts of the fields in the arguments of `requests`, for each way to run `function`.
    fn ways_to_run(&'a self, function: Place<'a>, requests: &[&ParsedCallStatement]) -> Vec<Texts> {
        let arguments = requests.iter().flat_map(|call| &call.metadata.arguments);
        // An unknown field stands there as it is written.
        let is_read = |name: &str| arguments.clone().any(|a| a.value.contains(name));
        let mut objects = BTreeMap::<&str, Read>::new();
        walk_named(function.node, &mut |node| {
            let selector = function.at(node);
            if let Some(object) = selector.field("operand")
                && let Some(field) = selector.field("field").map(Place::text)
                && is_read(selector.text())
                && let Some(datatype) = self.type_of(object)
            {
                let known = objects.entry(object.text());
                let known = known.or_insert((datatype, BTreeMap::new()));
                known.1.insert(selector.text(), field);
            }
        });
        let mut ways = vec![Texts::new()];
        for read in objects.values() {
            let mut all = self.given.borrow_mut();
            let made = all.entry(read.clone()).or_insert_with(|| self.made(read));
            // The values of two objects can exclude each other.
            if ways.len() == 1 && !made.is_empty() || made.len() == 1 {
                let pairs = ways.iter().flat_map(|w| made.iter().map(move |m| [w, m]));
                let merged = pairs.map(|pair| pair.into_iter().flat_map(Texts::clone).collect());
                ways = merged.collect();
            }
        }
        ways
    }

    /// The known texts of the fields for each way to make the struct; empty if there are too many.
    fn made(&'a self, (datatype, fields): &Read<'a>) -> BTreeSet<Texts> {
        let mut makers = BTreeMap::<_, (Place, Vec<(&str, Place)>)>::new();
        for (name, field) in fields {
            let mut holders = self.with_embedded(datatype.clone()).into_iter();
            let holder = holders.find(|holder| self.field(holder, field).is_some());
            let values = holder.and_then(|holder| self.field_values(&holder, field));
            for value in values.unwrap_or_default() {
                let maker = value.at(maker(value.node).unwrap_or(value.node));
                let key = (&maker.file.record.file_path, maker.node.start_byte());
                let given = makers.entry(key).or_insert((maker, Vec::new()));
                given.1.push((*name, value));
            }
        }
        let (mut found, mut dirs) = (BTreeSet::new(), BTreeSet::new());
        for (maker, given) in makers.into_values() {
            let mut pending = vec![Vec::new()];
            while let Some(callers) = pending.pop() {
                let outermost = *callers.last().unwrap_or(&maker);
                let texts = given
                    .iter()
                    .map(|(name, value)| match self.text(*value, &callers) {
                        Err(Unknown::Caller) => None,
                        text => Some(
                            text.ok()
                                .and_then(|t| Some((name.to_string(), plain_text(&t)?))),
                        ),
                    });
                if let Some(texts) = texts.collect::<Option<Vec<_>>>() {
                    found.insert(Texts::from_iter(texts.into_iter().flatten()));
                    dirs.insert(outermost.file.dir());
                } else {
                    pending.extend(self.with_callers(maker, &callers));
                    if self.has_other_uses(outermost) == Some(true) {
                        found.insert(Texts::new());
                    }
                }
                // Two programs can share this code, each with its own values.
                if found.len() + pending.len() > MAX_WAYS || dirs.len() > 1 {
                    return BTreeSet::new();
                }
            }
        }
        found
    }
}

/// The literal around the value of a field, else the function that assigns it.
fn maker(value: Node<'_>) -> Option<Node<'_>> {
    let mut around = std::iter::successors(value.parent(), Node::parent);
    let literal = around.find(|n| n.kind() == "composite_literal");
    literal.or_else(|| enclosing_declaration(value))
}

/// The `requests` of `function` if fields have `texts`. Without one where a name with no value
/// follows on such a text, as in `http.Get(c.base + path)`.
fn statements(function: Place, texts: &Texts, requests: &[&ParsedCallStatement]) -> Calls {
    let (record, code) = (function.file.record, &function.file.code);
    let signature = callable_signature(function.node, code);
    let mut callables = record.callables.iter().map(|c| &c.metadata);
    let callable = callables.find(|c| c.signature == signature && !texts.is_empty());
    let Some(callable) = callable else {
        return requests.iter().copied().cloned().collect();
    };
    let given = texts.iter().map(|(name, text)| {
        let (key, mut given) = unknown_value(&Scope::Global, name);
        (given.value, given.literal) = (text.clone(), true);
        (key, given)
    });
    let globals = record.assignments.iter();
    let globals = globals.filter(|(key, _)| key.scope == Scope::Global);
    let globals = globals.map(|(key, value)| (key.clone(), value.clone()));
    let names = globals.chain(given).collect();
    let mut calls = Vec::new();
    collect_call_statements(function.node, code, callable, &names, &mut calls);
    let is_name = |text: &str| text.starts_with(|c: char| c.is_alphanumeric() || "_{".contains(c));
    calls.retain(|call| {
        let mut arguments = call.metadata.arguments.iter();
        requests.iter().any(|own| at(own) == at(call))
            && !arguments.any(|a| a.value.split(END).skip(1).any(is_name))
    });
    for argument in calls.iter_mut().flat_map(|c| &mut c.metadata.arguments) {
        argument.value = argument.value.replace(END, "");
    }
    calls
}

/// `text` with the bare names of variables of the environment, as in other targets. `None` for
/// this machine, which does not tell the service.
fn plain_text(text: &str) -> Option<String> {
    let mut parts = text.split(OPEN);
    let first = parts.next()?.to_string();
    let text = parts.fold(first, |text, part| text + &part.replacen('}', "", 1));
    let (_, host) = text.split_once("://").unwrap_or(("", &text));
    let is_local = is_reflexive(&format!("http://{host}"), &[], &[]);
    let is_known = !text.is_empty() && !text.contains('"') && !is_local;
    // `http://beta:8080/path` is a name of the path, and can be trimmed.
    let end = (!text.ends_with('/')).then_some(END);
    is_known.then(|| text.chars().chain(end).collect())
}

#[cfg(test)]
mod tests {
    use crate::extraction::{extract_syntactic, identify, resolve_package_constants};

    const CLIENT: &str = "type client struct{ url, token string }\n\nfunc newClient(url string) *client { return &client{url: url} }\n\nfunc (c *client) items() { http.Get(c.url + \"/items\") }\n";

    /// The urls of the requests in files of one package or, with a path, of several.
    fn urls(sources: &[(&str, &str)]) -> Vec<String> {
        let parse = |(path, code): &(&str, &str)| {
            let imports = "import (\n\t\"net/http\"\n\t\"os\"\n)";
            let code = format!("package p\n\n{imports}\n\n{code}");
            extract_syntactic(&code, path).unwrap().into()
        };
        let mut files: Vec<_> = sources.iter().map(parse).collect();
        resolve_package_constants(&mut files);
        files.iter_mut().for_each(identify);
        let calls = files.iter().flat_map(|file| &file.raw_restcalls);
        calls.map(|call| call.item.target_uri.clone()).collect()
    }

    fn with_client(code: &str) -> Vec<String> {
        urls(&[("p/client.go", CLIENT), ("p/main.go", code)])
    }

    #[test]
    fn values_of_a_field() {
        for (code, expected) in [
            (
                r#"func main() { newClient("http://b:1").items() }"#,
                "http://b:1/items",
            ),
            (
                r#"func main() { newClient(os.Getenv("B_URL")).items() }"#,
                "B_URL/items",
            ),
            (
                r#"func main() { c := &client{url: "http://b:1"}; c.items() }"#,
                "http://b:1/items",
            ),
            (
                r#"func main() { c := new(client); c.url = "http://b:1"; c.items() }"#,
                "http://b:1/items",
            ),
            (
                r#"func from(u string) *client { return newClient(u) }
func main() { from("http://b:1").items() }"#,
                "http://b:1/items",
            ),
        ] {
            assert_eq!(with_client(code), [expected], "{code}");
        }
        let two =
            r#"func main() { newClient("http://b:1").items(); newClient("http://c:1").items() }"#;
        assert_eq!(with_client(two), ["http://b:1/items", "http://c:1/items"]);
    }

    #[test]
    fn unknown_values() {
        let unknown = with_client("");
        assert!(!unknown[0].contains("://"), "{unknown:?}");
        for code in [
            "func main() { newClient(os.Args[1]).items() }",
            r#"func main() { newClient("http://localhost:1").items() }"#,
        ] {
            assert_eq!(with_client(code), unknown, "{code}");
        }
        let test = [
            ("p/client.go", CLIENT),
            (
                "p/a_test.go",
                r#"func f() { newClient("http://b:1").items() }"#,
            ),
        ];
        assert_eq!(urls(&test), unknown);
        // Also made in a way that is not seen.
        let provided = r#"func main() { provide(newClient); newClient("http://b:1").items() }"#;
        assert_eq!(with_client(provided), [&unknown[0], "http://b:1/items"]);
    }

    #[test]
    fn a_name_behind_the_text_keeps_the_request_unknown() {
        let code = r#"func (c *client) do(path string) { http.Get(c.url + path) }
func main() { newClient("http://b:1").do("/all") }"#;
        assert!(with_client(code).iter().all(|url| url != "http://b:1path"));
    }

    #[test]
    fn many_constructors_and_callers() {
        let chain = |i| {
            format!(
                "func f{i}(u string) *client {{ f{0}(u); return f{0}(u) }}\n",
                i + 1
            )
        };
        let chain: String = (0..30).map(chain).collect();
        let last = "func f30(u string) *client { return newClient(u) }\nfunc main() { f0(\"http://b:1\").items() }";
        let calls = |i| format!("func g{i}() {{ newClient(\"http://b{i}:1\").items() }}\n");
        let calls: String = (0..2000).map(calls).collect();
        let start = std::time::Instant::now();
        assert_eq!(with_client(&format!("{chain}{last}")).len(), 1);
        assert_eq!(with_client(&calls).len(), 1);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
