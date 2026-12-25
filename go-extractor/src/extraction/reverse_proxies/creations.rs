//! Where a file makes a reverse proxy, and the expressions that give its target.

use tree_sitter::Node;

use super::HTTPUTIL;
use super::bindings::{Binding, assigned, assigned_in, binding, uses};
use super::enclosing_declaration;
use super::project::{Place, Source};
use crate::extraction::shared::{node_text, operands, walk_named};

pub(super) struct Creation<'a> {
    pub place: Place<'a>,
    /// A URL or a host each.
    pub targets: Vec<Place<'a>>,
}

/// Fields of `httputil.ReverseProxy` that hold the function that sets the target.
const REWRITERS: &[&str] = &["Director", "Rewrite"];
/// What gives the outgoing request its host, below the parameter of a rewriter.
const HOSTS: &[&str] = &["URL", "URL.Host", "Out.URL", "Out.URL.Host"];

pub(super) fn creations<'a>(file: &'a Source<'a>) -> Vec<Creation<'a>> {
    let Some(httputil) = file.alias_of(HTTPUTIL) else {
        return Vec::new();
    };
    let code = file.code.as_str();
    let constructor = format!("{httputil}.NewSingleHostReverseProxy");
    let literal = format!("{httputil}.ReverseProxy");
    let mut found = Vec::new();
    walk_named(file.tree.root_node(), &mut |node| {
        let is = |field, name: &str| {
            let part: Option<Node> = node.child_by_field_name(field);
            part.is_some_and(|part| node_text(part, code) == name)
        };
        let targets = match node.kind() {
            "call_expression" if is("function", &constructor) => {
                let arguments = node.child_by_field_name("arguments").map(operands);
                arguments.unwrap_or_default().into_iter().take(1).collect()
            }
            "composite_literal" if is("type", &literal) => rewriters_in(node, code)
                .into_iter()
                .flat_map(|rewriter| hosts(rewriter, code).unwrap_or_default())
                .collect(),
            _ => return,
        };
        let targets = replaced(node, targets, code);
        found.push(Creation {
            place: Place { node, file },
            targets: targets
                .into_iter()
                .map(|node| Place { node, file })
                .collect(),
        });
    });
    found
}

/// `targets` of the proxy made at `creation`, after the rewriters that are set later. One that
/// leaves the host alone changes nothing; after one that cannot be read, no target is known.
fn replaced<'a>(creation: Node<'a>, targets: Vec<Node<'a>>, code: &str) -> Vec<Node<'a>> {
    let mut targets = targets;
    for rewriter in later_rewriters(creation, code) {
        match rewriter.and_then(|rewriter| Some((rewriter, hosts(rewriter, code)?))) {
            None => targets.clear(),
            Some((_, hosts)) if hosts.is_empty() => {}
            Some((rewriter, hosts)) => {
                if !is_conditional(rewriter, creation) {
                    targets.clear();
                }
                targets.extend(hosts);
            }
        }
    }
    targets
}

/// Whether `node` lies in a branch that `creation` does not lie in.
fn is_conditional(node: Node, creation: Node) -> bool {
    std::iter::successors(node.parent(), Node::parent)
        .take_while(|scope| !scope.byte_range().contains(&creation.start_byte()))
        .any(|scope| scope.kind() == "if_statement" || scope.kind().ends_with("_case"))
}

/// The rewriters in the fields of a literal.
fn rewriters_in<'a>(literal: Node<'a>, code: &str) -> Vec<Node<'a>> {
    let body = literal.child_by_field_name("body");
    fields(body.into_iter().flat_map(operands), code)
        .filter(|(key, _)| REWRITERS.contains(key))
        .map(|(_, value)| value)
        .collect()
}

/// Name and value of the keyed ones of the elements of a literal.
pub(super) fn fields<'a, 'c>(
    elements: impl Iterator<Item = Node<'a>>,
    code: &'c str,
) -> impl Iterator<Item = (&'c str, Node<'a>)> {
    elements
        .filter(|element| element.kind() == "keyed_element")
        .filter_map(move |element| {
            let key = element.child_by_field_name("key")?;
            let value = element.child_by_field_name("value")?;
            Some((node_text(key, code), operands(value).first().copied()?))
        })
}

/// The rewriters that are set on the variable or field of the proxy: `proxy.Director = ..`.
fn later_rewriters<'a>(creation: Node<'a>, code: &str) -> Vec<Option<Node<'a>>> {
    let mut found = Vec::new();
    for variable in uses(creation, code) {
        let field = variable
            .parent()
            .filter(|p| p.kind() == "selector_expression");
        let name = field.and_then(|f| f.child_by_field_name("field"));
        let statement = field.and_then(|f| f.parent()?.parent());
        let Some((field, statement)) = field.zip(statement) else {
            continue;
        };
        let is_rewriter = name.is_some_and(|n| REWRITERS.contains(&node_text(n, code)));
        let is_set = statement.child_by_field_name("left") == field.parent();
        if is_rewriter && is_set && statement.kind() == "assignment_statement" {
            found.push(assigned(statement, node_text(field, code), code));
        }
    }
    let holder = assigned_field(creation).zip(enclosing_declaration(creation));
    if let Some((field, function)) = holder {
        for rewriter in REWRITERS {
            let target = format!("{}.{rewriter}", node_text(field, code));
            found.extend(assigned_in(function, &target, code));
        }
    }
    found
}

/// `s.proxy` of `s.proxy = creation`.
fn assigned_field(creation: Node<'_>) -> Option<Node<'_>> {
    let pointer = creation.parent()?;
    let list = match pointer.kind() {
        "unary_expression" => pointer.parent()?,
        _ => pointer,
    };
    let statement = list
        .parent()
        .filter(|s| s.kind() == "assignment_statement")?;
    let left = operands(statement.child_by_field_name("left")?);
    let [field] = left[..] else {
        return None;
    };
    (field.kind() == "selector_expression").then_some(field)
}

/// What a rewriter, a closure or a variable that holds one, sets as host or URL. `None` if it
/// is something else.
fn hosts<'a>(rewriter: Node<'a>, code: &str) -> Option<Vec<Node<'a>>> {
    let closure = match rewriter.kind() {
        "identifier" => match binding(rewriter, code) {
            Binding::Local { value, .. } => value,
            _ => None,
        },
        _ => Some(rewriter),
    };
    let closure = closure.filter(|c| c.kind() == "func_literal")?;
    let parameters = closure.child_by_field_name("parameters").map(operands);
    let request = parameters
        .unwrap_or_default()
        .first()
        .and_then(|p| super::bindings::names(*p).first().copied());
    let Some(request) = request.map(|name| node_text(name, code)) else {
        // `func(*http.Request) {}`
        return Some(Vec::new());
    };
    let hosts: Vec<String> = HOSTS.iter().map(|h| format!("{request}.{h}")).collect();
    let set_url = format!("{request}.SetURL");
    let mut found = Vec::new();
    walk_named(closure, &mut |node| match node.kind() {
        "assignment_statement" => {
            found.extend(hosts.iter().filter_map(|host| assigned(node, host, code)));
        }
        "call_expression" => {
            let function = node.child_by_field_name("function");
            if function.is_some_and(|f| node_text(f, code) == set_url) {
                let arguments = node.child_by_field_name("arguments").map(operands);
                found.extend(arguments.and_then(|a| a.first().copied()));
            }
        }
        _ => {}
    });
    Some(found)
}
