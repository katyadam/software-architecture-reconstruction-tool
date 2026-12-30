//! Arguments that a call gets from a list, `fetch(*args)`, and the calls of a function that is passed
//! on: `pool.submit(fetch, url)`, `asyncio.to_thread(fetch, url)` and `pool.map(fetch, urls)`.

use std::collections::VecDeque;

use models::CallStatement;
use statix::util::named_operands;
use tree_sitter::Node;

use super::extractor::argument;
use crate::extraction::{
    common::node_text,
    restcalls::identification::{HTTP_METHODS, module_level::LIBRARIES},
};

/// Functions that run the argument at this position with those behind it.
const RUNNERS: [(&str, usize); 4] = [
    ("partial", 0),
    ("run_in_executor", 1),
    ("run_in_threadpool", 0),
    ("to_thread", 0),
];

/// Longest list whose elements are read.
const MAX_ELEMENTS: usize = 32;

/// The operands of `args`, an `argument_list`, with the elements of `*list` in its place.
pub(super) fn operands<'t>(args: Node<'t>, code: &str) -> Vec<Node<'t>> {
    let operands = named_operands(args).into_iter();
    let operands = operands.flat_map(|operand| {
        let list = operand
            .named_child(0)
            .filter(|_| operand.kind() == "list_splat");
        let elements = list.and_then(|list| elements(list, code));
        elements.unwrap_or_else(|| vec![operand])
    });
    operands.collect()
}

/// The calls that `call` with these `operands` makes of the function among them. What the name of a
/// function stands for is told where the calls are read.
pub(super) fn calls_made(
    call: &CallStatement,
    operands: &[Node],
    code: &str,
) -> Vec<CallStatement> {
    let function = call.function_name.as_str();
    let last = function.rsplit('.').next();
    let runner = RUNNERS.iter().find(|(name, _)| last == Some(name));
    let is_submit = function.ends_with(".submit") || runner.is_some();
    let is_map = function == "map" || function.ends_with(".map");
    let operands = operands.get(runner.map_or(0, |(_, at)| *at)..);
    let operands = operands.filter(|_| is_submit || is_map);
    let Some((run, rest)) = operands.and_then(<[_]>::split_first) else {
        return vec![];
    };
    let is_whole = match last {
        Some("partial") => is_whole_request(*run, rest, code) && has_all(*run, rest, code),
        _ => runner.is_none() || is_whole_request(*run, rest, code),
    };
    if !can_be_function(*run, code) || !is_whole {
        return vec![];
    }
    let arguments = match rest {
        [_, ..] if is_submit => {
            vec![rest.iter().map(|node| argument(*node, code)).collect()]
        }
        // With a second list each call gets an element of both.
        [list, options @ ..]
            if is_map && options.iter().all(|o| o.kind() == "keyword_argument") =>
        {
            let elements = elements(*list, code).unwrap_or_default().into_iter();
            elements.map(|node| vec![argument(node, code)]).collect()
        }
        _ => vec![],
    };
    let name = node_text(*run, code);
    let calls = arguments.into_iter().map(|arguments| CallStatement {
        function_name: name.to_string(),
        arguments,
        is_self_invoke: name.starts_with("self"),
        ..call.clone()
    });
    calls.collect()
}

/// Is `run` a name, a method of the own object or a part of an import? A method of any other object
/// can be that of a dictionary.
fn can_be_function(run: Node, code: &str) -> bool {
    let Some(object) = run.child_by_field_name("object") else {
        return run.kind() == "identifier";
    };
    let object = node_text(object, code);
    let root = object.split('.').next().unwrap_or(object);
    matches!(object, "self" | "cls") || imported(root, run, code).is_some()
}

/// Is `run`, if its name is that of an HTTP method, from an HTTP library, and with a URL? Not
/// `cache.get` of another module, nor `partial(requests.get, timeout=5)`.
fn is_whole_request(run: Node, arguments: &[Node], code: &str) -> bool {
    let name = node_text(run, code);
    let root = name.split('.').next().unwrap_or(name);
    let method = name.rsplit('.').next().unwrap_or(name);
    let has_url = arguments.iter().any(|argument| {
        let name = argument.child_by_field_name("name");
        match argument.kind() {
            "keyword_argument" => name.is_some_and(|n| node_text(n, code) == "url"),
            kind => !kind.ends_with("_splat"),
        }
    });
    let is_request = HTTP_METHODS.contains(&method)
        || matches!(method, "request" | "stream" | "urlopen" | "Request");
    let is_own = matches!(root, "self" | "cls");
    !is_request || has_url && (is_own || is_library(run, code))
}

/// Is `run` a function of an HTTP library? Not of a part of it: `aiohttp.web.get` declares a route.
fn is_library(run: Node, code: &str) -> bool {
    let name = node_text(run, code);
    let root = name.split('.').next().unwrap_or(name);
    let full = imported(root, run, code).map(|module| module + &name[root.len()..]);
    let module = full.as_deref().and_then(|full| full.rsplit_once('.'));
    module.is_some_and(|(module, _)| module == "urllib.request" || LIBRARIES.contains(&module))
}

/// Does `partial(run, *arguments)` leave out nothing that the function needs? What it leaves out
/// comes later, so the URL or topic would be unknown or another argument. Only sure for functions
/// of the file and HTTP libraries.
fn has_all(run: Node, arguments: &[Node], code: &str) -> bool {
    let name = node_text(run, code);
    let root = name.split('.').next().unwrap_or(name);
    if imported(root, run, code).is_some() {
        return is_library(run, code);
    }
    let method = name.rsplit('.').next().unwrap_or(name);
    let name_of = |n: Node| n.child_by_field_name("name").map(|n| node_text(n, code));
    let mut functions = nodes(module_around(run).unwrap_or(run))
        .filter(|n| n.kind() == "function_definition" && name_of(*n) == Some(method))
        .peekable();
    functions.peek().is_some() && functions.all(|f| needs_no_more(f, arguments, code))
}

/// Do `arguments` stand for all parameters of `function` that have no default?
fn needs_no_more(function: Node, arguments: &[Node], code: &str) -> bool {
    let given = arguments.iter().filter(|a| !a.kind().ends_with("_splat"));
    let (named, plain): (Vec<&Node>, Vec<_>) = given.partition(|a| a.kind() == "keyword_argument");
    let is_named = |name: Option<Node>| {
        let mut names = named.iter().filter_map(|a| a.child_by_field_name("name"));
        name.is_some_and(|name| names.any(|n| node_text(n, code) == node_text(name, code)))
    };
    let parameters = function.child_by_field_name("parameters");
    let parameters = parameters.map(named_operands).unwrap_or_default();
    let mut left = parameters
        .into_iter()
        .filter(|n| !matches!(node_text(*n, code), "self" | "cls"))
        .skip(plain.len());
    left.all(|parameter| match parameter.kind() {
        "identifier" => is_named(Some(parameter)),
        // Not `*args: str`.
        "typed_parameter" => {
            let name = parameter.named_child(0);
            name.is_some_and(|n| n.kind() != "identifier") || is_named(name)
        }
        // The rest of a URL can come later too.
        _ => {
            let is_path = node_text(parameter, code).contains('/');
            !is_path || is_named(parameter.child_by_field_name("name"))
        }
    })
}

/// The full name of what an import that `place` sees calls `name`.
fn imported(name: &str, place: Node, code: &str) -> Option<String> {
    // From the outside in: most imports stand at the top.
    let mut pending: VecDeque<_> = module_around(place).into_iter().collect();
    while let Some(node) = pending.pop_front() {
        let is_around = node.byte_range().contains(&place.start_byte());
        if node.kind() == "function_definition" && !is_around {
            continue;
        }
        if !matches!(node.kind(), "import_statement" | "import_from_statement") {
            pending.extend(named_operands(node));
            continue;
        }
        let mut cursor = node.walk();
        for import in node.children_by_field_name("name", &mut cursor) {
            let alias = import.child_by_field_name("alias");
            let given = node_text(alias.unwrap_or(import), code);
            if given.split('.').next() != Some(name) {
                continue;
            }
            let full = node_text(import.child_by_field_name("name").unwrap_or(import), code);
            return Some(match node.child_by_field_name("module_name") {
                Some(module) => format!("{}.{full}", node_text(module, code)),
                // `import a.b` gives `a`.
                None if alias.is_none() => name.to_string(),
                None => full.to_string(),
            });
        }
    }
    None
}

fn module_around(node: Node) -> Option<Node> {
    std::iter::successors(Some(node), Node::parent).last()
}

/// The elements of `list`, a literal or a variable that is nothing else.
fn elements<'t>(list: Node<'t>, code: &str) -> Option<Vec<Node<'t>>> {
    let list = match list.kind() {
        "identifier" => only_value(list, code)?,
        _ => list,
    };
    let elements = matches!(list.kind(), "list" | "tuple").then(|| named_operands(list))?;
    let is_known =
        elements.len() <= MAX_ELEMENTS && elements.iter().all(|e| e.kind() != "list_splat");
    is_known.then_some(elements)
}

/// The value of the variable `name`, if the function around it, or else the module, sets it once
/// and does nothing with it but to read it or to pass it on.
// ponytail: a function that gets the list can change it; that needs a look at what it does.
fn only_value<'t>(name: Node<'t>, code: &str) -> Option<Node<'t>> {
    let mut around = std::iter::successors(name.parent(), Node::parent);
    let function = around.find(|n| n.kind() == "function_definition");
    let own = match function {
        Some(function) => value_in(function, name, code)?,
        None => None,
    };
    let module = module_around(name)?;
    let value = match own {
        Some(own) => own,
        None => value_in(module, name, code)??,
    };
    let is_before = function.is_some() && own.is_none() || value.start_byte() < name.start_byte();
    // The names in the list are read where the call is.
    let is_same = !is_bound_after(value, function.unwrap_or(module), code);
    (is_before && is_same).then_some(value)
}

/// Does `scope` bind one of the names in `list` after it? One before the list can be in the way
/// only if that is outside of `scope`.
fn is_bound_after(list: Node, scope: Node, code: &str) -> bool {
    let names: Vec<_> = identifiers(list).map(|n| node_text(n, code)).collect();
    let is_inside = scope.byte_range().contains(&list.start_byte());
    let is_bound = |node: &Node| {
        let Some(parent) = node.parent() else {
            return false;
        };
        let is_target = parent.child_by_field_name("left") == Some(*node)
            || parent.kind().ends_with("pattern")
            || parent.kind() == "pattern_list"
            || parent.kind().ends_with("parameter")
            || parent.kind() == "parameters";
        is_target && !(is_inside && node.start_byte() < list.start_byte())
    };
    !names.is_empty()
        && identifiers(scope).any(|n| is_bound(&n) && names.contains(&node_text(n, code)))
}

fn identifiers<'t>(node: Node<'t>) -> impl Iterator<Item = Node<'t>> {
    nodes(node).filter(|node| node.kind() == "identifier")
}

fn nodes<'t>(node: Node<'t>) -> impl Iterator<Item = Node<'t>> {
    let mut pending = vec![node];
    std::iter::from_fn(move || {
        let node = pending.pop()?;
        pending.extend(named_operands(node));
        Some(node)
    })
}

/// The value that `scope` gives the variable `name`, if it does. `None` if that is not sure.
fn value_in<'t>(scope: Node<'t>, name: Node, code: &str) -> Option<Option<Node<'t>>> {
    let mut value = None;
    let mut pending = vec![scope];
    while let Some(node) = pending.pop() {
        if node != scope && matches!(node.kind(), "function_definition" | "class_definition") {
            // One that it sets there is another variable.
            value_in(node, name, code)?;
            continue;
        }
        pending.extend(named_operands(node));
        if node.kind() != "identifier" || node_text(node, code) != node_text(name, code) {
            continue;
        }
        let parent = node.parent()?;
        let is = |field: &str| parent.child_by_field_name(field) == Some(node);
        match parent.kind() {
            "assignment" if is("left") && value.is_none() => {
                value = Some(parent.child_by_field_name("right")?);
            }
            "list_splat" | "argument_list" => {}
            "for_statement" | "for_in_clause" if is("right") => {}
            // Not the variable.
            "attribute" if is("attribute") => {}
            "keyword_argument" if is("name") => {}
            _ => return None,
        }
    }
    Some(value)
}
