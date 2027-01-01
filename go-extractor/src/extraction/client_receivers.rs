//! Which calls of `x.Get(url)` send an HTTP request, by the type of `x`.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::str::FromStr;

use models::ir::{language_rules::ProjectFiles, project::TypedFileRecord};
use models::{HttpMethod, ParsedCallStatement};
use statix::strings::is_number;
use tree_sitter::Node;

use super::block_scopes::{declared, is_scope};
use super::package_constants::Source;
use super::project_types::{
    project::{Place, Project},
    types::Struct,
};
use super::shared::{node_text, walk_named};
use super::uncalled_functions::dead;

/// The HTTP method of a function that sends a request to its first argument.
pub(super) fn verb(name: &str) -> Option<HttpMethod> {
    // A chain over several lines has a space after the dot.
    let name = name.trim();
    let is_title = name.starts_with(char::is_uppercase) && name.ends_with(char::is_lowercase);
    let method = if name == "PostForm" { "POST" } else { name };
    HttpMethod::from_str(method).ok().filter(|_| is_title)
}

/// `net/http`, or a library whose client has the same methods.
pub(super) fn is_http_library(module: &str) -> bool {
    module == "net/http"
        || module.ends_with("/go-retryablehttp")
        || module.contains("go-resty/resty")
        || module.starts_with("resty.dev/")
}

fn is_http_client(datatype: &Struct) -> bool {
    // The directory of a vendored package.
    let module = datatype.dir.rsplit("/vendor/").next().unwrap_or_default();
    let name = datatype.name.as_str();
    let is_client = matches!(name, "Client" | "DefaultClient");
    // `client.R()`, `resty.New()`
    let is_fluent = name == "Request" || name.starts_with("New");
    is_http_library(module) && (is_client || is_fluent && module != "net/http")
}

/// `client.R()`, `request.SetBody(..)` give a client again, `client.Header()` does not.
pub(super) fn gives_builder(holder: &Struct, method: &str) -> bool {
    let builders = ["R", "New", "Set", "Add", "With", "Enable", "Disable"];
    is_http_client(holder)
        && holder.dir != "net/http"
        && builders.iter().any(|start| method.starts_with(start))
}

/// Finds the calls in all files.
pub(super) fn resolve(files: &mut [TypedFileRecord], sources: &[Source]) {
    let records: Vec<&TypedFileRecord> = sources.iter().map(|s| &files[s.index]).collect();
    let paths = ProjectFiles::new(records.iter().map(|f| f.file_path.as_str()));
    let texts = records.iter().zip(sources);
    let texts = texts.map(|(file, source)| (Path::new(&file.file_path), &source.text));
    let texts: HashMap<_, _> = texts.collect();
    let read = |path: &Path| {
        let text = texts.get(path).map(|text| text.to_string());
        text.or_else(|| std::fs::read_to_string(path).ok())
    };
    let mut project = Project::new(&records, &paths, &read);
    project.dead = dead(files);
    let find = |at| {
        let calls = project.client_calls(at).unwrap_or_default();
        (project.with_given_fields(at, &calls), calls)
    };
    let found: Vec<_> = (0..records.len()).map(find).collect();
    for (source, (given, calls)) in sources.iter().zip(found) {
        let file = &mut files[source.index];
        file.declared_types.client_calls = calls;
        if let Some(statements) = given {
            file.call_statements = statements;
        }
    }
}

impl<'a> Project<'a> {
    fn client_calls(&'a self, at: usize) -> Option<BTreeSet<(u32, u32)>> {
        let is_candidate = |call: &&ParsedCallStatement| {
            let call = &call.metadata;
            // `result.Get(0)` of a mock is no reason to parse the file.
            let url = call.arguments.first().map_or("0", |url| &url.value);
            let name = call.function_name.rsplit_once('.').map(|(_, name)| name);
            name.and_then(verb).is_some() && !is_number(url)
        };
        let calls = self.records[at].call_statements.iter();
        let candidates: BTreeSet<_> = calls.filter(is_candidate).map(super::at).collect();
        let file = (!candidates.is_empty()).then(|| self.source(at))??;
        let mut found = BTreeSet::new();
        // The type of a receiver, worked out once for a block and a declaration of its variable.
        let mut known = HashMap::new();
        // Where the last declaration of a name ends.
        let mut ends = HashMap::new();
        walk_named(file.tree.root_node(), &mut |node| {
            for (name, _) in declared(node) {
                ends.insert(node_text(name, &file.code), node.end_byte());
            }
            let span = (node.start_byte() as u32, node.end_byte() as u32);
            let callee = Place { node, file }.field("function");
            let Some(callee) = callee.filter(|_| candidates.contains(&span)) else {
                return;
            };
            let block = std::iter::successors(node.parent(), Node::parent).find(|n| is_scope(*n));
            let mut names = callee.text().split(['.', '(', ')', '*', '&']);
            let variable = names.find(|name| !name.is_empty());
            let end = variable.and_then(|name| ends.get(name)).copied();
            // `c := c.Get(..)` still has the variable before.
            let key = (block, callee.text(), end, end > Some(node.start_byte()));
            if *known.entry(key).or_insert_with(|| self.is_client(callee)) {
                found.insert(span);
            }
        });
        Some(found)
    }

    /// Whether the method `callee` sends an HTTP request, by the type of its receiver.
    fn is_client(&'a self, callee: Place<'a>) -> bool {
        let method = callee.field("field").map_or("", Place::text);
        let datatype = callee.field("operand").and_then(|r| self.any_type_of(r));
        for holder in datatype.map_or(Vec::new(), |found| self.with_embedded(found, "")) {
            if is_http_client(&holder) {
                return true;
            }
            // It can add something to the url, or do something else.
            if self.method(&holder, method).is_some() {
                return false;
            }
            let members = self.members(&holder).into_iter();
            let mut methods = members.filter_map(|(_, member)| member.strip_prefix(method));
            if let Some(signature) = methods.find(|rest| rest.starts_with('(')) {
                // `(url string) (*http.Response, error)`
                let first = signature.split([',', ')']).next().unwrap_or_default();
                return first.ends_with("string") && signature.contains("*http.Response");
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use crate::extraction::{extract_syntactic, identify, resolve_package_constants};

    /// The requests, as `GET /items`, of a file that declares `top` and runs `body` in a method of
    /// `api`.
    fn requests(top: &str, body: &str) -> Vec<String> {
        let code = format!(
            "package main\n\nimport (\n\t\"net/http\"\n\t\"net/url\"\n\t\"github.com/go-resty/resty/v2\"\n\t\"github.com/hashicorp/go-retryablehttp\"\n\tv3 \"resty.dev/v3\"\n)\n\n{top}\n\nfunc (c *api) load() {{\n{body}\n}}\n"
        );
        let mut files = vec![extract_syntactic(&code, "p/main.go").unwrap().into()];
        resolve_package_constants(&mut files);
        files.iter_mut().for_each(identify);
        let calls = files[0].raw_restcalls.iter().map(|call| &call.item);
        calls
            .map(|call| format!("{} {}", call.http_method.as_str(), call.target_uri))
            .collect()
    }

    fn of_field(datatype: &str, call: &str) -> Vec<String> {
        requests(&format!("type api struct {{ x {datatype} }}"), call)
    }

    #[test]
    fn verbs_of_a_client() {
        for (verb, method) in [
            ("Get", "GET"),
            ("Head", "HEAD"),
            ("Post", "POST"),
            ("PostForm", "POST"),
        ] {
            let call = format!(r#"c.x.{verb}("/items", nil)"#);
            assert_eq!(
                of_field("*http.Client", &call),
                [format!("{method} /items")]
            );
        }
        for verb in ["Put", "Patch", "Delete", "Options"] {
            let call = format!(r#"c.x.R().SetBody(nil).{verb}("/items")"#);
            let found = [format!("{} /items", verb.to_uppercase())];
            assert_eq!(of_field("*resty.Client", &call), found);
            assert_eq!(of_field("*v3.Client", &call), found);
        }
    }

    #[test]
    fn receivers_with_the_type_of_a_client() {
        let api = "type api struct { *http.Client }\n";
        let getter = "type getter interface { Get(url string) (*http.Response, error) }\n";
        for (top, call) in [
            (api, r#"c.Get("/items")"#),
            (api, r#"c.Client.Get("/items")"#),
            (
                "type api struct{ *base }\ntype base struct{ http.Client }",
                r#"c.Get("/items")"#,
            ),
            (
                &format!("{getter}type api struct{{ x getter }}"),
                r#"c.x.Get("/items")"#,
            ),
            (
                &format!("{getter}type all interface {{ getter }}\ntype api struct{{ x all }}"),
                r#"c.x.Get("/items")"#,
            ),
            (
                "type api struct{}\nfunc (c *api) web() (*http.Client, error) { return nil, nil }",
                "w, _ := c.web()\nw.Get(\"/items\")",
            ),
            (
                "type api struct{}\nvar w = resty.New()",
                r#"w.R().Get("/items")"#,
            ),
            (api, r#"http.DefaultClient.Get("/items")"#),
            (
                "type api struct { *resty.Client }",
                "c.R().\n\tSetHeader(\"a\", \"b\").\n\tGet(\"/items\")",
            ),
            (
                "type api struct{}\nfunc (c *api) web() (w *http.Client, err error) { return nil, nil }",
                "w, _ := c.web()\nw.Get(\"/items\")",
            ),
            (api, r#"retryablehttp.Get("/items")"#),
        ] {
            assert_eq!(requests(top, call), ["GET /items"], "{top} {call}");
        }
    }

    #[test]
    fn other_receivers() {
        let own = "type store struct { *http.Client }\nfunc (s *store) Get(key string) string { return key }\ntype api struct { x *store }";
        assert!(requests(own, r#"c.x.Get("/items")"#).is_empty());
        assert!(of_field("url.Values", r#"c.x.Get("/items")"#).is_empty());
        let keys =
            "type keys interface { Get(key string) ([]byte, error) }\ntype api struct { x keys }";
        assert!(requests(keys, r#"c.x.Get("/items")"#).is_empty());
        assert!(of_field("*http.Client", "c.x.CloseIdleConnections()").is_empty());
        assert!(of_field("*v3.Client", r#"c.x.Header().Get("/items")"#).is_empty());
        assert!(requests("type api struct {}", r#"http.Delete("/items")"#).is_empty());
        let router = "type router interface { Get(path string, h func(w http.ResponseWriter, r *http.Request)) }\ntype api struct { x router }";
        assert!(requests(router, r#"c.x.Get("/items", nil)"#).is_empty());
        let generic = "type store[K comparable, V any] struct { *http.Client }\nfunc (s *store[K, V]) Get(key string) (v V) { return }\ntype api struct { x *store[string, int] }";
        assert!(requests(generic, r#"c.x.Get("/items")"#).is_empty());
        // Without a known type the name decides, for `Get` and `Post`.
        let named = r#"client.Get("/items")
client.Delete("/items")"#;
        assert_eq!(of_field("int", named), ["GET /items"]);
    }

    #[test]
    fn a_variable_with_two_types() {
        let types = "type api struct {}\ntype store struct {}\nfunc (s *store) Get(key string) *http.Client { return nil }";
        let body = r#"x := &store{}
x.Get("/key")
if true {
	x := x.Get("/key")
	x.Get("/items")
}
x.Get("/key")
func(x *http.Client) { x.Get("/more") }(nil)"#;
        assert_eq!(requests(types, body), ["GET /items", "GET /more"]);
    }

    #[test]
    fn a_sent_request_counts_once() {
        let api = "type api struct {}";
        for body in [
            r#"client.Do(http.NewRequest("PUT", "/items", nil))"#,
            "r, _ := http.NewRequest(\"PUT\", \"/items\", nil)\nclient.Do(r)",
            "r, _ := retryablehttp.NewRequest(\"PUT\", \"/items\", nil)\nclient.Do(r)",
        ] {
            assert_eq!(requests(api, body), ["PUT /items"], "{body}");
        }
    }
}
