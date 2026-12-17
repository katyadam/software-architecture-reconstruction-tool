//! Export of Pass-2 code elements (identified, not evaluated or matched) with file and line.

use models::ir::project::{ProjectIR, TypedFileRecord};
use models::{Endpoint, MessageEdge, RestCall};
use serde::Serialize;
use std::{fs, path::Path};

#[derive(Serialize, Default, Debug, PartialEq)]
pub struct CodeElementsExport {
    pub endpoints: Vec<EndpointElement>,
    pub restcalls: Vec<RestCallElement>,
    pub message_edges: Vec<MessageEdgeElement>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct EndpointElement {
    pub file_path: String,
    pub line: Option<usize>,
    pub function_name: String,
    pub http_method: models::HttpMethod,
    pub uri: String,
    pub router_variable: Option<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct RestCallElement {
    pub file_path: String,
    pub line: Option<usize>,
    pub function_name: String,
    pub http_method: models::HttpMethod,
    pub target_uri: String,
    pub call_arguments: Vec<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct MessageEdgeElement {
    pub file_path: String,
    pub line: Option<usize>,
    pub function_name: String,
    pub protocol: models::CommunicationProtocol,
    pub role: models::MessageRole,
    pub destination_kind: models::MessageDestinationKind,
    pub destination: String,
    pub exchange: Option<String>,
    pub routing_key: Option<String>,
    pub queue: Option<String>,
    pub topic: Option<String>,
    pub handler: Option<String>,
}

/// Builds the export, reading each file with elements once to locate lines.
pub fn export(ir: &ProjectIR, project_dir: &Path) -> CodeElementsExport {
    let mut files: Vec<&TypedFileRecord> = ir.files.iter().collect();
    files.sort_by(|a, b| a.file_path.cmp(&b.file_path));
    let mut out = CodeElementsExport::default();
    for file in files {
        if file.endpoints.is_empty()
            && file.raw_restcalls.is_empty()
            && file.raw_message_edges.is_empty()
        {
            continue;
        }
        let text = fs::read_to_string(&file.file_path).unwrap_or_default();
        let path = relative_path(&file.file_path, project_dir);
        out.endpoints
            .extend(file.endpoints.iter().map(|e| endpoint(e, &path, &text)));
        out.restcalls
            .extend(file.raw_restcalls.iter().map(|r| restcall(r, &path, &text)));
        out.message_edges.extend(
            file.raw_message_edges
                .iter()
                .map(|m| message_edge(m, &path, &text)),
        );
    }
    out
}

fn endpoint(e: &Endpoint, path: &str, text: &str) -> EndpointElement {
    EndpointElement {
        file_path: path.to_string(),
        line: endpoint_line(text, e),
        function_name: e.function_name.clone(),
        http_method: e.http_method,
        uri: e.uri.clone(),
        router_variable: e.router_variable.clone(),
    }
}

/// Route annotations sit above the handler, so the handler line comes first. Routes built by
/// concatenation (`base + "/x"`) fall back to the full route, then its last segment.
fn endpoint_line(text: &str, e: &Endpoint) -> Option<usize> {
    let last_segment = e.uri.rfind('/').map_or("", |i| &e.uri[i..]);
    find_line(text, "", &e.function_name)
        .or_else(|| find_line(text, &e.uri, ""))
        .or_else(|| find_line(text, last_segment, ""))
}

fn restcall(r: &RestCall, path: &str, text: &str) -> RestCallElement {
    RestCallElement {
        file_path: path.to_string(),
        line: find_line(text, &r.target_uri, &r.function_name),
        function_name: r.function_name.clone(),
        http_method: r.http_method,
        target_uri: r.target_uri.clone(),
        call_arguments: r.call_arguments.iter().map(|a| a.value.clone()).collect(),
    }
}

fn message_edge(m: &MessageEdge, path: &str, text: &str) -> MessageEdgeElement {
    MessageEdgeElement {
        file_path: path.to_string(),
        line: find_line(text, &m.destination, &m.function_name),
        function_name: m.function_name.clone(),
        protocol: m.protocol.clone(),
        role: m.role.clone(),
        destination_kind: m.destination_kind.clone(),
        destination: m.destination.clone(),
        exchange: m.exchange.clone(),
        routing_key: m.routing_key.clone(),
        queue: m.queue.clone(),
        topic: m.topic.clone(),
        handler: m.handler.clone(),
    }
}

fn relative_path(file_path: &str, project_dir: &Path) -> String {
    let path = Path::new(file_path);
    path.strip_prefix(project_dir)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// 1-based line of `anchor` at or after the line naming the function (its bare name, e.g.
/// `list_orders` from `svc.list_orders` or `HttpEntity cancel(String id)`). Falls back to the
/// function's line, then to the first `anchor` anywhere, then `None`.
// ponytail: text search, first match; exact spans need position fields in the models.
pub fn find_line(text: &str, anchor: &str, function_name: &str) -> Option<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let find_from = |needle: &str, from: usize| {
        (!needle.is_empty())
            .then(|| lines.iter().skip(from).position(|l| l.contains(needle)))
            .flatten()
            .map(|i| i + from)
    };
    let anchor = anchor.trim();
    let name = bare_name(function_name);
    let function_line = (!name.is_empty())
        .then(|| lines.iter().position(|l| declares(l, name)))
        .flatten();
    function_line
        .and_then(|f| find_from(anchor, f))
        .or(function_line)
        .or_else(|| find_from(anchor, 0))
        .map(|i| i + 1)
}

/// True when `line` holds `name` as a whole identifier directly followed by `(`.
fn declares(line: &str, name: &str) -> bool {
    let is_ident = |c: char| c.is_alphanumeric() || c == '_';
    line.match_indices(name).any(|(i, _)| {
        let before = line[..i].chars().next_back();
        let after = line[i + name.len()..].trim_start().chars().next();
        !before.is_some_and(is_ident) && after == Some('(')
    })
}

fn bare_name(function_name: &str) -> &str {
    function_name
        .split('(')
        .next()
        .unwrap_or("")
        .rsplit(['.', ':', '/', '#', ' '])
        .find(|s| !s.is_empty())
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "import x\n@app.get(\"/orders\")\ndef list_orders():\n    pass\n";

    #[test]
    fn anchor_after_function_line() {
        let text = "from s import url\ndef call():\n    x = 1\n    get(url)\n";
        assert_eq!(find_line(text, "url", "svc.call"), Some(4));
    }

    #[test]
    fn falls_back_to_function_line() {
        assert_eq!(find_line(TEXT, "{BASE}/x", "app.py::list_orders"), Some(3));
    }

    #[test]
    fn anchor_anywhere_without_function() {
        assert_eq!(find_line(TEXT, "/orders", "missing"), Some(2));
    }

    #[test]
    fn java_signature_uses_method_name() {
        let text = "class C {\n  @GetMapping\n  public HttpEntity cancel(String id) {}\n}";
        assert_eq!(
            find_line(text, "/api/x", "HttpEntity cancel(@PathVariable String id)"),
            Some(3)
        );
    }

    #[test]
    fn function_name_is_whole_identifier() {
        let text = "from c import get_url\nx = get_url\ndef get(u):\n    requests.get(url)\n";
        assert_eq!(find_line(text, "url", "svc.get"), Some(4));
    }

    #[test]
    fn endpoint_uses_handler_line() {
        let text = "@app.get(\"/\")\ndef index():\n    return redirect(\"/\")\n";
        assert_eq!(find_line(text, "", "index"), Some(2));
    }

    #[test]
    fn concatenated_route_uses_last_segment() {
        let text = "const base = \"/api\"\nmux.HandleFunc(\"GET \"+base+\"/welcome\", h)\n";
        let e = Endpoint {
            uri: "/api/welcome".into(),
            function_name: "handler GET /api/welcome".into(),
            ..Default::default()
        };
        assert_eq!(endpoint_line(text, &e), Some(2));
    }

    #[test]
    fn absent_is_none() {
        assert_eq!(find_line(TEXT, "/nope", "missing"), None);
        assert_eq!(find_line(TEXT, "", ""), None);
    }

    #[test]
    fn path_is_project_relative() {
        assert_eq!(
            relative_path("/x/proj/order/app.py", Path::new("/x/proj")),
            "order/app.py"
        );
        assert_eq!(
            relative_path("other/a.py", Path::new("/x/proj")),
            "other/a.py"
        );
    }
}
