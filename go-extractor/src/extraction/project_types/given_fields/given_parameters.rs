//! The parameters in the url of a request: `http.Get(u + path)`. The request counts once for each
//! call of its function that passes known texts, also through functions that pass them on.

use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;

use models::ParsedCallStatement;

use super::{Calls, Place, Project, known_text, selectors};
use crate::extraction::{
    at,
    call_statements::{MARK, collect_call_statements},
    project_types::bindings::{enclosing_declaration, named},
    shared::parse_http_method_value,
};

/// Most calls that are followed for one request. With more it also stays unknown.
const MAX_CALLS: usize = 4096;

/// The calls of a function, with marks around the names of its parameters, and its selectors.
pub(in crate::extraction) type Marked<'a> = Rc<(Calls, Vec<Place<'a>>)>;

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
            is_open = is_open || calls.is_empty() || self.has_other_uses(outermost) != Some(false);
            if count > MAX_CALLS {
                return Some((found, true));
            }
            for callers in calls {
                let (caller, others) = callers.split_last()?;
                let around = enclosing_declaration(caller.node);
                let given = self.given_by(&request, outermost, *caller);
                is_open |= given.as_ref().is_none_or(|given| given.contains(&None));
                let mut others = others.iter().chain([&function]);
                // A recursive call passes on what the function gets itself.
                let is_recursive = others.any(|o| enclosing_declaration(o.node) == around);
                let given = given.into_iter().flatten().flatten();
                let given = given.filter(|request| !is_recursive || !is_marked(request));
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
        let (record, bytes) = (function.file.record, function.node.byte_range());
        let mut calls = record.call_statements.iter();
        let inner = calls.find(|c| bytes.contains(&(at(c).0 as usize)))?;
        let hash = inner.metadata.enclosing_function_hash.as_ref()?;
        let mut callables = record.callables.iter().map(|c| &c.metadata);
        let (node, code) = ((function.node, true), &function.file.code);
        let (callable, mut found) = (callables.find(|c| c.hash == *hash)?, Vec::new());
        collect_call_statements(node, code, callable, &record.assignments, &mut found);
        let found = Rc::new((found, selectors(function.node, function.file)));
        self.marked.borrow_mut().insert(key, found.clone());
        Some(found)
    }

    /// `request` with what `call` passes to the function around `inner`, for each of the values that
    /// its arguments have together: `None` if they leave it unknown.
    fn given_by(
        &'a self,
        request: &ParsedCallStatement,
        inner: Place<'a>,
        call: Place<'a>,
    ) -> Option<Vec<Option<ParsedCallStatement>>> {
        // ponytail: programs that share a package pass their own values, so only calls inside it.
        if inner.file.dir() != call.file.dir() {
            return None;
        }
        let name = call.at(enclosing_declaration(call.node)?).field("name");
        let dead = self.dead.get(Path::new(&call.file.dir()));
        if name.is_some_and(|name| dead.is_some_and(|dead| dead.contains(name.text()))) {
            return Some(Vec::new());
        }
        let parameters = enclosing_declaration(inner.node)?.child_by_field_name("parameters")?;
        let span = (call.node.start_byte() as u32, call.node.end_byte() as u32);
        let around = self.marked_calls(call)?;
        let calls = around.0.iter().filter(|c| at(c) == span);
        let calls = calls.flat_map(|c| self.for_each_way(&around.1, c));
        let given = calls.map(|given| {
            filled(request, |name| {
                let (index, _) = named(parameters, name, &inner.file.code)?;
                let value = &given.metadata.arguments.get(index)?.value;
                let is_method = parse_http_method_value(value).is_some();
                let is_known = given.literal_arguments.get(index)? | is_url_part(value);
                // An unknown field of the caller says nothing about those of this function.
                let host = value.split("://").last()?.split('/').next()?;
                let is_field = around.1.iter().any(|field| host.contains(field.text()));
                let known = known_text(name, &value.replace('"', ""));
                (is_method || is_known && !is_field).then_some(known?.1)
            })
        });
        let mut given: Vec<_> = given.collect();
        given.dedup();
        // Nothing if calls in this place are not collected.
        (!given.is_empty()).then_some(given)
    }
}

fn is_marked(call: &ParsedCallStatement) -> bool {
    (call.metadata.arguments.iter()).any(|argument| argument.value.contains(MARK))
}

/// `call` with what `given` tells for the marked names. An unknown one stays as a name, but there is
/// no url if that or another name can be a part of the host.
fn filled(
    call: &ParsedCallStatement,
    given: impl Fn(&str) -> Option<String>,
) -> Option<ParsedCallStatement> {
    let mut call = call.clone();
    let name = call.metadata.function_name.rsplit('.').next()?;
    // Behind the method and the context.
    let url = name.starts_with("NewRequest") as usize + name.ends_with("WithContext") as usize;
    for (at, argument) in call.metadata.arguments.iter_mut().enumerate() {
        let mut text = String::new();
        for (index, part) in argument.value.split(MARK).enumerate() {
            let (_, host) = text.split_once("://").unwrap_or(("", &text));
            let known = (index % 2 == 1).then(|| given(part)).flatten();
            let is_name = index > 0 && part.starts_with(|c: char| c.is_alphanumeric() || c == '_');
            if at == url && known.is_none() && is_name && !host.contains('/') {
                return None;
            }
            let part = known.as_deref().unwrap_or(part);
            // Code that trims `/`, or adds it or a scheme if there is none, saw the mark only.
            if text.ends_with("://") && part.contains("://") {
                text.clear();
            } else if part.starts_with('/') {
                text.truncate(text.trim_end_matches('/').len());
            }
            let is_host = part
                .split('/')
                .next()
                .is_some_and(|start| start.contains(':'));
            if at == url && text.is_empty() && is_host && !part.contains("://") {
                text += "http://";
            }
            text += part;
        }
        argument.value = text;
    }
    Some(call)
}

/// Is `value`, which is not only made of literals, a part of a request?
fn is_url_part(value: &str) -> bool {
    let setting = value.split(['/', ':']).next().unwrap_or_default();
    let in_setting = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
    // Also nothing, before the first slash.
    setting.chars().all(in_setting) || value.contains("://")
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
        let empty = r#"get("http://b:1", "")"#;
        assert_eq!(called(PAIR, empty), ["basepath"]);
        let lookup = r#"get("http://b:1", "/items/" + vars(r)["id"])"#;
        assert_eq!(called(PAIR, lookup), ["http://b:1/items/vars(r)[id]"]);
        let other = "func get(u string, r *http.Request) { http.Get(u + r.URL.Path) }";
        assert_eq!(called(other, r#"get("http://b:1", r)"#), ["ur.URL.Path"]);
        let host = r#"get("b:1", "/items")"#;
        assert_eq!(called(PAIR, host), ["http://b:1/items"]);
        let trimmed = r#"func load(u string) { http.Get(strings.TrimRight(u, "/") + "/items") }"#;
        assert_eq!(
            called(trimmed, r#"load("http://b:1/")"#),
            ["http://b:1/items"]
        );
        let send = "func send(method, u string) { http.NewRequest(method, u, nil) }";
        assert_eq!(
            called(send, r#"send(http.MethodPost, "http://b:1")"#),
            ["http://b:1"]
        );
        let proxy = r#"func load(u string) { http.Get("http://c:1/to?url=" + u) }"#;
        assert_eq!(
            called(proxy, r#"load("http://b:1")"#),
            ["http://c:1/to?url=http://b:1"]
        );
        let kind = "func get(u, kind string) { http.Post(u, kind, nil) }";
        assert_eq!(called(kind, path), ["http://b:1"]);
        let branch = r#"u := "http://b:1"; if ok { u = os.Args[1] }; load(u)"#;
        assert_eq!(called(LOAD, branch), ["http://b:1", "u"]);
        // The field is one of the caller.
        let field = "type api struct{ url string }\nfunc newApi() *api { return &api{url: \"http://b:1\"} }\nfunc (c *api) load(u string) { http.Get(u) }\ntype orders struct{ api *api; url string }\nfunc (c *orders) list() { c.api.load(c.url + \"/items\") }";
        assert_eq!(called(field, ""), unknown);
        let test = r#"func f() { load("http://b:1") }"#;
        assert_eq!(urls(&[LOAD, "func main() {}", test]), unknown);
    }

    #[test]
    fn base_at_the_start_of_a_format() {
        let code = r#"func load(u string, id int) { http.Get(fmt.Sprintf("%s/items/%d", u, id)) }"#;
        let two = r#"load("http://b:1", 7); load("http://c:1", 8)"#;
        assert_eq!(
            called(code, two),
            ["http://b:1/items/id", "http://c:1/items/id"]
        );
        let open = r#"load("http://b:1", 7); load(os.Args[1], 8)"#;
        let found = called(code, open);
        assert_eq!(
            (found.len(), &*found[0]),
            (2, "http://b:1/items/id"),
            "{found:?}"
        );
    }

    #[test]
    fn name_of_the_function_for_something_else() {
        let load = r#"load("http://b:1"); "#;
        for other in [
            r#"println("load failed")"#,
            "s := stats{}; s.load = 1",
            "/* load */",
        ] {
            assert_eq!(
                called(LOAD, &format!("{load}{other}")),
                ["http://b:1"],
                "{other}"
            );
        }
        for value in [
            "f := load; f(x)",
            "use(load)",
            "h := hooks{run: load}",
            "go run(1, load)",
        ] {
            assert_eq!(
                called(LOAD, &format!("{load}{value}")),
                ["http://b:1", "u"],
                "{value}"
            );
        }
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
            (r#"if ok { u = "http://" + u }; http.Get(u)"#, "http://b:1"),
        ] {
            let function = format!("func load(_, u string, n ...string) {{ {body} }}\n");
            let found = called(&function, r#"load("http://d:1", "http://b:1", "x", "y")"#);
            assert_eq!(found, [expected], "{body}");
        }
    }

    #[test]
    fn requests_stay_in_their_method() {
        let code = r#"type users struct{}
type orders struct{}
func (u *users) load(path string) { http.Get("http://b:1" + path) }
func (o *orders) load(path string) { http.Get("http://c:1" + path) }
func main() { (&users{}).load("/u"); (&orders{}).load("/o") }"#;
        let code = format!("package p\n\nimport \"net/http\"\n\n{code}");
        let mut files = vec![extract_syntactic(&code, "p/a.go").unwrap().into()];
        resolve_package_constants(&mut files);
        files.iter_mut().for_each(identify);
        let hash =
            |call: &models::ParsedCallStatement| call.metadata.enclosing_function_hash.clone();
        let calls = files[0].call_statements.iter();
        let calls: Vec<_> = calls
            .filter(|c| c.metadata.function_name == "http.Get")
            .collect();
        // As written and with the passed path.
        for (base, other) in [("b:1", "c:1"), ("c:1", "b:1")] {
            let of = |base| {
                calls
                    .iter()
                    .filter(move |c| c.metadata.arguments[0].value.contains(base))
            };
            assert_eq!(of(base).count(), 2);
            assert!(of(base).all(|c| of(base).all(|d| hash(c) == hash(d))));
            assert!(of(base).all(|c| of(other).all(|d| hash(c) != hash(d))));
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
