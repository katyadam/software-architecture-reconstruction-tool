//! The parameters in the url of a request: `http.Get(u + path)`. The request counts once for each
//! call of its function that passes known texts, also through functions that pass them on.

use std::collections::VecDeque;
use std::rc::Rc;

use models::ParsedCallStatement;

use super::bindings::{enclosing_declaration, named};
use super::given_fields::{known_text, selectors};
use super::project::{Place, Project};
use crate::extraction::{
    at,
    call_statements::{MARK, collect_call_statements},
    package_constants::is_text_value,
    shared::parse_http_method_value,
};

/// Most calls that are followed for one request. With more it also stays unknown.
const MAX_CALLS: usize = 4096;

type Calls = Vec<ParsedCallStatement>;
/// The calls of a function, with marks around the names of its parameters, and its selectors.
pub(super) type Marked<'a> = Rc<(Calls, Vec<Place<'a>>)>;

impl<'a> Project<'a> {
    /// The request `call` of `function` for each known way to run it, and whether there are others.
    /// `None` if it reads no parameter.
    pub(super) fn with_given_parameters(
        &'a self,
        function: Place<'a>,
        fields: &[Place<'a>],
        call: &ParsedCallStatement,
    ) -> Option<(Calls, bool)> {
        let own = self.marked_calls(function)?;
        let own = own.0.iter().filter(|c| at(c) == at(call));
        let mut pending: VecDeque<_> = own.map(|c| (c.clone(), Vec::new())).collect();
        if !pending.iter().any(|(request, _)| is_marked(request)) {
            return None;
        }
        let (mut found, mut is_open, mut count) = (Vec::new(), false, 0);
        while let Some((request, callers)) = pending.pop_front() {
            if !is_marked(&request) {
                // Which of two clients the caller has is not known.
                match &self.for_each_way(fields, &request)[..] {
                    [known] => found.push(known.clone()),
                    _ => is_open = true,
                }
                continue;
            }
            let outermost = *callers.last().unwrap_or(&function);
            let calls = self.with_callers(function, &callers);
            count += calls.len();
            is_open |= calls.is_empty() || self.has_other_uses(outermost) != Some(false);
            if count > MAX_CALLS {
                return Some((found, true));
            }
            for callers in calls {
                let given = self.given_by(&request, outermost, *callers.last()?);
                is_open |= given.is_none();
                let around = callers.iter().chain([&function]);
                let mut around: Vec<_> = around.map(|c| enclosing_declaration(c.node)).collect();
                let caller = around.remove(callers.len() - 1);
                // A recursive call passes on what the function gets itself.
                let is_new = |r: &_| !is_marked(r) || !around.contains(&caller);
                let given = given.into_iter().flatten().filter(is_new);
                pending.extend(given.map(|request| (request, callers.clone())));
            }
        }
        is_open |= found.is_empty();
        Some((found, is_open))
    }

    fn marked_calls(&'a self, place: Place<'a>) -> Option<Marked<'a>> {
        let function = place.at(enclosing_declaration(place.node)?);
        let key = function.node.id();
        if let Some(known) = self.marked.borrow().get(&key) {
            return Some(known.clone());
        }
        let (name, record) = (function.field("name")?.text(), function.file.record);
        let mut callables = record.callables.iter().map(|c| &c.metadata);
        let (node, code) = ((function.node, true), &function.file.code);
        let (callable, mut found) = (callables.find(|c| c.name == name)?, Vec::new());
        collect_call_statements(node, code, callable, &record.assignments, &mut found);
        let found = Rc::new((found, selectors(function.node, function.file)));
        self.marked.borrow_mut().insert(key, found.clone());
        Some(found)
    }

    /// `request` with what `call` passes to the function around `inner`, for each of the values that
    /// its arguments have together. `None` if one of them leaves it unknown.
    fn given_by(
        &'a self,
        request: &ParsedCallStatement,
        inner: Place<'a>,
        call: Place<'a>,
    ) -> Option<Calls> {
        // ponytail: another program can share a package, with its own values. Follow calls from
        // other packages once the programs of a package are known.
        if inner.file.dir() != call.file.dir() {
            return None;
        }
        let parameters = enclosing_declaration(inner.node)?.child_by_field_name("parameters")?;
        let (start, end) = (call.node.start_byte() as u32, call.node.end_byte() as u32);
        let around = self.marked_calls(call)?;
        let calls = around.0.iter().filter(|c| at(c) == (start, end));
        let calls = calls.flat_map(|c| self.for_each_way(&around.1, c));
        let given = calls.map(|given| {
            filled(request, |name| {
                let (index, _) = named(parameters, name, &inner.file.code)?;
                let value = &given.metadata.arguments.get(index)?.value;
                let is_known = given.literal_arguments.get(index)? | is_url_part(value);
                let text = || self.text(*call.arguments().get(index)?, &[]).ok();
                let text = if is_known { value } else { &text()? };
                Some(known_text(name, text)?.1)
            })
        });
        given.collect()
    }
}

fn is_marked(call: &ParsedCallStatement) -> bool {
    let mut arguments = call.metadata.arguments.iter();
    arguments.any(|argument| argument.value.contains(MARK))
}

/// `call` with what `given` tells for the marked names. An unknown one stays as a name, but there is
/// no url if it can be a part of the host.
fn filled(
    call: &ParsedCallStatement,
    given: impl Fn(&str) -> Option<String>,
) -> Option<ParsedCallStatement> {
    let mut call = call.clone();
    for argument in &mut call.metadata.arguments {
        let mut text = String::new();
        for (index, part) in argument.value.split(MARK).enumerate() {
            let (_, host) = text.split_once("://").unwrap_or(("", &text));
            let known = if index % 2 == 0 { None } else { given(part) };
            if index % 2 == 1 && known.is_none() && !host.contains('/') {
                return None;
            }
            text += known.as_deref().unwrap_or(part);
        }
        argument.value = text;
    }
    Some(call)
}

/// Is `value`, which is not only made of literals, a part of a request?
fn is_url_part(value: &str) -> bool {
    let starts = ["/", "http://", "https://"];
    starts.iter().any(|start| value.starts_with(start))
        || is_text_value(value, false)
        || parse_http_method_value(value).is_some()
}

#[cfg(test)]
mod tests {
    use crate::extraction::{extract_syntactic, identify, resolve_package_constants};

    /// The urls of the requests in the files of one package.
    fn urls(sources: &[&str]) -> Vec<String> {
        let parse = |(at, code): (usize, &&str)| {
            let imports = "import (\n\t\"net/http\"\n\t\"os\"\n)";
            let code = format!("package p\n\n{imports}\n\n{code}");
            let path = ["p/a.go", "p/b.go", "p/c_test.go"][at];
            extract_syntactic(&code, path).unwrap().into()
        };
        let mut files: Vec<_> = sources.iter().enumerate().map(parse).collect();
        resolve_package_constants(&mut files);
        files.iter_mut().for_each(identify);
        let calls = files.iter().flat_map(|file| &file.raw_restcalls);
        calls.map(|call| call.item.target_uri.clone()).collect()
    }

    const PAIR: &str = "func get(base, path string) { http.Get(base + path) }\n";
    const LOAD: &str = "func load(u string) { http.Get(u) }\n";

    /// The urls of `function` with the calls `main` in another file.
    fn called(function: &str, main: &str) -> Vec<String> {
        urls(&[function, &format!("func main() {{ {main} }}")])
    }

    #[test]
    fn values_of_one_call_belong_together() {
        let two = r#"get("http://b:1", "/items"); get("http://c:1", "/orders")"#;
        assert_eq!(called(PAIR, two), ["http://b:1/items", "http://c:1/orders"]);
        let more = format!(
            "{PAIR}func first(b string) {{ get(b, \"/items\") }}\nfunc second(b string) {{ get(b, \"/orders\") }}"
        );
        let two = r#"first("http://b:1"); second("http://c:1")"#;
        assert_eq!(
            called(&more, two),
            ["http://b:1/items", "http://c:1/orders"]
        );
        let each = r#"for _, u := range []string{"http://b:1", "http://c:1"} { go load(u) }"#;
        assert_eq!(called(LOAD, each), ["http://c:1", "http://b:1"]);
    }

    #[test]
    fn a_path_for_the_client_with_one_base() {
        let client = "type client struct{ url string }\nfunc newClient(url string) *client { return &client{url: url} }\nfunc (c *client) get(path string) { http.Get(c.url + path) }\n";
        let one = r#"newClient("http://b:1").get("/items")"#;
        assert_eq!(called(client, one), ["http://b:1/items"]);
        // Which client gets which path is not known.
        let two =
            r#"newClient("http://b:1").get("/items"); newClient("http://c:1").get("/orders")"#;
        let found = called(client, two);
        assert!(found.iter().all(|url| !url.contains('/')), "{found:?}");
    }

    #[test]
    fn unknown_arguments() {
        let unknown = ["u"];
        for main in [
            "",
            "load(os.Args[1])",
            "use(load)",
            r#"load("http://localhost:1")"#,
        ] {
            assert_eq!(called(LOAD, main), unknown, "{main}");
        }
        let one = r#"load("http://b:1/items"); load(os.Args[1])"#;
        assert_eq!(called(LOAD, one), ["http://b:1/items", "u"]);
        // An unknown path is no part of a host, an unknown id is one of the path.
        let path = r#"get("http://b:1", os.Args[1])"#;
        assert_eq!(called(PAIR, path), ["basepath"]);
        let id = "func get(u, id string) { http.Get(u + \"/items/\" + id) }\n";
        assert_eq!(called(id, path), ["http://b:1/items/id"]);
        let test = r#"func f() { load("http://b:1") }"#;
        assert_eq!(urls(&[LOAD, "func main() {}", test]), unknown);
    }

    #[test]
    fn parameters_that_change() {
        for (body, expected) in [
            (r#"u += "/items"; http.Get(u)"#, "http://b:1/items"),
            (r#"v := u; v += "/items"; http.Get(v)"#, "http://b:1/items"),
            (r#"u = "http://c:1"; http.Get(u)"#, "http://c:1"),
            (r#"if ok { u := "http://c:1"; http.Get(u) }"#, "http://c:1"),
            ("u = read(); http.Get(u)", "read()"),
            (r#"http.Get(u); u = "x""#, "http://b:1"),
        ] {
            let function = format!("func load(_, u string, n ...string) {{ {body} }}\n");
            let found = called(&function, r#"load("http://d:1", "http://b:1", "x", "y")"#);
            assert_eq!(found, [expected], "{body}");
        }
    }

    #[test]
    fn recursion_and_many_callers() {
        let own = "func load(u string) { http.Get(u); load(u); load(u + \"/a\") }\n";
        assert_eq!(called(own, r#"load("http://b:1")"#), ["http://b:1"]);
        assert_eq!(called(own, ""), ["u"]);
        let twice = |i| format!("func f{}(u string) {{ f{i}(u); f{i}(u) }}\n", i + 1);
        let chain: String = (0..30).map(twice).collect();
        let chain = LOAD.replace("load", "f0") + &chain;
        let start = std::time::Instant::now();
        assert_eq!(called(&chain, r#"f30("http://b:1")"#), ["u"]);
        let calls: String = (0..1000)
            .map(|i| format!("load(\"http://b{i}:1\"); "))
            .collect();
        assert_eq!(called(LOAD, &calls).len(), 1000);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
