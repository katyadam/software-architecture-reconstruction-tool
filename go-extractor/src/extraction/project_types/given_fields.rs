//! The base url of a request in a field: `c.base` of `http.Get(c.base + "/items")`. The request
//! counts once for each text that literals, assignments and constructors give the field.

pub(super) mod given_parameters;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use models::{Import, ParsedCallStatement, interaction_kind::is_reflexive, placeholders::OPEN};
use tree_sitter::Node;

use super::{
    bindings::enclosing_declaration,
    project::{Place, Project, Source},
    types::Struct,
};
use crate::extraction::{
    at,
    client_receivers::{is_http_library, verb},
    imports::package_name,
    reverse_proxies::values::Unknown,
    shared::walk_named,
};

/// Most ways to make a struct that are told apart. With more its fields stay unknown.
const MAX_WAYS: usize = 64;
/// Around the text of a field.
const END: char = '\u{1}';

type Calls = Vec<ParsedCallStatement>;
/// Texts of fields such as `c.base`.
pub(super) type Texts = BTreeMap<String, String>;
/// What gives values, the struct it assigns them to, and the values.
type Maker<'a, 'n> = (Place<'a>, Option<&'a str>, BTreeMap<&'n str, Place<'a>>);
/// A struct and some of its fields: `c.base` -> `base`.
pub(super) type Read<'a> = (Struct, BTreeMap<&'a str, &'a str>);

impl<'a> Project<'a> {
    /// The calls of a file, with the values of fields in requests. `clients`: calls on a client.
    pub(in crate::extraction) fn with_given_fields(
        &'a self,
        file: usize,
        clients: &BTreeSet<(u32, u32)>,
    ) -> Option<Calls> {
        let record = self.records[file];
        let place_of = |call: &ParsedCallStatement| {
            let (package, name) = call.metadata.function_name.rsplit_once('.')?;
            let used = |i: &Import| is_http_library(&i.orig_module) && package_name(i) == package;
            let is_verb = verb(name).is_some() || name.starts_with("NewRequest");
            let is_library = is_verb && record.imports.iter().any(used);
            let is_request = is_library || clients.contains(&at(call));
            let file = is_request.then(|| self.source(file))??;
            let (start, end) = (at(call).0 as usize, at(call).1 as usize);
            let root = file.tree.root_node();
            let node = root.descendant_for_byte_range(start, end)?;
            Some((enclosing_declaration(node)?, file))
        };
        let (mut calls, mut fields) = (Vec::new(), HashMap::new());
        let mut stays = HashMap::new();
        for call in &record.call_statements {
            let Some((function, source)) = place_of(call) else {
                calls.push(call.clone());
                continue;
            };
            let fields = fields.entry(function.id());
            let fields = fields.or_insert_with(|| selectors(function, source));
            let is_open = *stays.entry(at(call)).or_insert_with(|| {
                let (node, file) = (function, source);
                let given = self.with_given_parameters(Place { node, file }, fields, call);
                let (given, is_open) = given.unwrap_or((Vec::new(), true));
                calls.extend(given);
                is_open
            });
            if is_open {
                calls.extend(self.for_each_way(fields, call));
            }
        }
        (!fields.is_empty()).then_some(calls)
    }

    /// `call` with the texts of the `fields` in its arguments, for each way to run its function.
    fn for_each_way(&'a self, fields: &[Place<'a>], call: &ParsedCallStatement) -> Calls {
        // An unknown field stands there as it is written.
        let arguments = &call.metadata.arguments;
        let is_read = |name| arguments.iter().any(|a| a.value.contains(name));
        let mut objects = BTreeMap::<&str, Read>::new();
        for selector in fields.iter().filter(|field| is_read(field.text())) {
            if let Some(object) = selector.field("operand")
                && let Some(field) = selector.field("field").map(Place::text)
                && let Some(datatype) = self.type_of(object)
            {
                let known = objects.entry(object.text());
                let known = known.or_insert((datatype.clone(), BTreeMap::new()));
                if known.0 != datatype {
                    return vec![call.clone()];
                }
                known.1.insert(selector.text(), field);
            }
        }
        let mut calls = vec![call.clone()];
        for read in objects.values() {
            let mut all = self.given.borrow_mut();
            let made = all.entry(read.clone()).or_insert_with(|| self.made(read));
            // The values of two objects can exclude each other.
            if calls.len() == 1 && !made.is_empty() || made.len() == 1 {
                let ways = made.iter();
                let given =
                    ways.flat_map(|texts| calls.iter().map(|c| with_texts(c.clone(), texts)));
                calls = given.collect();
                calls.dedup();
            }
        }
        calls
    }

    /// The known texts of the fields for each way to make the struct, by a literal or in a function
    /// that assigns them; empty if there are too many.
    fn made(&'a self, read: &Read<'a>) -> BTreeSet<Texts> {
        self.ways(self.makers(read), |_, value, inside| {
            self.text(value, inside)
        })
    }

    /// The literals and functions that give values to the fields of a struct.
    pub(in crate::extraction) fn makers<'n>(
        &'a self,
        (datatype, fields): &Read<'n>,
    ) -> Vec<Maker<'a, 'n>> {
        let mut makers = Vec::<Maker>::new();
        for (name, field) in fields {
            let mut holders = self.with_embedded(datatype.clone(), field).into_iter();
            let holder = holders.find(|holder| self.field(holder, field).is_some());
            let values = holder.and_then(|holder| self.field_values(&holder, field));
            for value in values.unwrap_or_default() {
                let mut around = std::iter::successors(value.node.parent(), Node::parent);
                let literal = around.find(|n| n.kind() == "composite_literal");
                let maker = literal.or_else(|| enclosing_declaration(value.node));
                let maker = value.at(maker.unwrap_or(value.node));
                let statement = value.node.parent().and_then(|list| list.parent());
                let statement = statement.filter(|s| s.kind() == "assignment_statement");
                let object = statement.and_then(|s| value.at(s).text().split(*field).next());
                // A function can assign to two objects, or twice to a field.
                let mut free = makers.iter_mut().filter(|m| !m.2.contains_key(name));
                match free.find(|m| m.0.node == maker.node && m.1 == object) {
                    Some((.., given)) => drop(given.insert(name, value)),
                    None => makers.push((maker, object, BTreeMap::from([(*name, value)]))),
                }
            }
        }
        makers
    }

    /// The known texts for each way to run `makers`; empty if there are too many.
    pub(in crate::extraction) fn ways(
        &'a self,
        makers: Vec<Maker<'a, '_>>,
        read: impl Fn(&str, Place<'a>, &[Place<'a>]) -> Result<String, Unknown<'a>>,
    ) -> BTreeSet<Texts> {
        let (mut found, mut dirs) = (BTreeSet::new(), BTreeSet::new());
        for (maker, _, given) in makers {
            let mut pending = vec![Vec::new()];
            while let Some(callers) = pending.pop() {
                let outermost = *callers.last().unwrap_or(&maker);
                let text = |(name, value): (&&str, &Place<'a>)| match read(name, *value, &callers) {
                    Err(Unknown::Caller) => None,
                    text => Some(text.ok().and_then(|text| known_text(name, &text))),
                };
                if let Some(texts) = given.iter().map(text).collect::<Option<Vec<_>>>() {
                    found.insert(texts.into_iter().flatten().collect());
                    dirs.insert(outermost.file.dir());
                } else {
                    let more = self.with_callers(maker, &callers);
                    let is_lost = more.is_empty() && !callers.is_empty();
                    pending.extend(more);
                    if is_lost || self.has_other_uses(outermost) == Some(true) {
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

fn selectors<'a>(function: Node<'a>, file: &'a Source<'a>) -> Vec<Place<'a>> {
    let mut found = Vec::new();
    walk_named(function, &mut |node| {
        if node.kind() == "selector_expression" {
            found.push(Place { node, file });
        }
    });
    found
}

/// `call` with `texts` in its arguments. In `c.basepath`, of `c.base + path`, there is no field, and
/// `beta:80/items` is no url.
fn with_texts(mut call: ParsedCallStatement, texts: &Texts) -> ParsedCallStatement {
    let is_name = |c: char| c.is_alphanumeric() || "_.{([".contains(c);
    for argument in &mut call.metadata.arguments {
        let mut value = argument.value.clone();
        for (name, text) in texts.iter().rev() {
            value = value.replace(name, &format!("{END}{text}{END}"));
        }
        let others: Vec<_> = value.split(END).step_by(2).collect();
        let is_part = |pair: &[&str]| pair[0].ends_with(is_name) || pair[1].starts_with(is_name);
        let is_url = value.contains("://") || !value.contains(':');
        if is_url && !others.windows(2).any(is_part) {
            argument.value = value.replace(END, "");
        }
    }
    call
}

/// `name` and `text`, with bare names of variables. `None` for this machine: it tells no service.
fn known_text(name: &str, text: &str) -> Option<(String, String)> {
    let mut parts = text.split(OPEN);
    let first = parts.next()?.to_string();
    let text = parts.fold(first, |text, part| text + &part.replacen('}', "", 1));
    let (_, host) = text.split_once("://").unwrap_or(("", &text));
    let is_local = is_reflexive(&format!("http://{host}"), &[], &[]);
    (!text.is_empty() && !text.contains('"') && !is_local).then(|| (name.to_string(), text))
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
    fn two_values_in_one_function() {
        let twice = r#"func main() {
	a := new(client)
	a.url = "http://b:1"
	b := new(client)
	b.url = "http://c:1"
}"#;
        assert_eq!(with_client(twice), ["http://b:1/items", "http://c:1/items"]);
        let mixed = r#"func main() {
	a := new(client)
	a.url = "http://b:1"
	b := new(client)
	b.url = "http://c:1"
	b.token = "/orders"
}
func (c *client) get() { http.Get(c.url + c.token) }"#;
        let found = with_client(mixed);
        assert!(
            found.contains(&"http://c:1/orders".to_string()),
            "{found:?}"
        );
        assert!(
            !found.contains(&"http://b:1/orders".to_string()),
            "{found:?}"
        );
        let two = r#"type other struct{ url string }
type server struct {
	known client
	unknown *other
}
func (s *server) run() { http.Get(s.known.url + "/a"); http.Get(s.unknown.url + "/b") }
func main() { s := &server{known: client{url: "http://b:1"}, unknown: &other{url: os.Args[1]}}; s.run() }"#;
        let found = with_client(two);
        assert!(found.contains(&"http://b:1/a".to_string()), "{found:?}");
        assert!(!found.contains(&"http://b:1/b".to_string()), "{found:?}");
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
