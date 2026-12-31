//! The elements of known lists, given to the code that runs for each: the body of a loop, or a lambda
//! as in `LIST.forEach(url -> rest.delete(url))`.

use std::collections::{HashMap, HashSet};

use models::{
    ParsedCallStatement, ParsedCallable,
    ir::{
        ast::{Expr, Stmt},
        syntax::DeclaredTypes,
    },
};
use statix::util::named_operands;
use tree_sitter::{Node, Tree};

use super::{declared_values::Declared, url_starts::Requests};
use crate::extraction::{
    endpoints::declaring_type::type_path,
    fields::{bound_name, descendants, field_text},
};

/// Longest list whose elements are read.
const MAX_ELEMENTS: usize = 32;

/// Longest chain of names that an element is read through, before or after the loop.
const MAX_NAMES: usize = 2;

/// Gives the variables of the loops and lambdas in `callables` a value from each element, if they
/// only start the urls of requests. `callables` and `calls`: all of the file of `tree`.
pub(in crate::extraction) fn pass(
    tree: &Tree,
    code: &str,
    types: &DeclaredTypes,
    calls: &[ParsedCallStatement],
    callables: &mut [ParsedCallable],
) {
    let declared = Declared::new(tree, code);
    let requests = Requests::new(code, calls);
    let nodes = descendants(tree.root_node());
    let changed = nodes
        .iter()
        .filter_map(|node| changed_list(*node, code))
        .collect();
    let known = nodes.into_iter().filter_map(|node| {
        let (run, texts) = run_for_each(node, &declared, types, &changed)?;
        let name = declared.text(variable(run)?);
        // Also behind the loop: a caller can see the last element there.
        let mut around = std::iter::successors(Some(run), Node::parent);
        let method = around.find(|n| n.kind() == "method_declaration");
        let starts = requests.start_with(name, method.unwrap_or(run), MAX_NAMES);
        let vals = texts.into_iter().map(Expr::Literal).collect();
        let span = (run.start_byte() as u32, run.end_byte() as u32);
        starts.then_some((span, (name, Expr::Joined { vals })))
    });
    let known: HashMap<_, _> = known.collect();
    for ParsedCallable { ast, .. } in callables {
        fill(&mut ast.statements, &known, &mut None);
    }
}

/// `list` of `list.set(0, x)`: only that changes a list with a fixed number of elements.
// ponytail: a method that gets the list can change it; that needs a look at what it does.
fn changed_list<'c>(node: Node, code: &'c str) -> Option<&'c str> {
    let arguments = named_operands(node.child_by_field_name("arguments")?);
    // Not `text.replaceAll("a", "b")`.
    let change = (field_text(node, "name", code), arguments.len());
    matches!(change, ("set", 2) | ("replaceAll", 1))
        .then(|| field_text(node, "object", code).trim_start_matches("this."))
}

/// The loop or lambda that `node` runs for each element of a list, with their texts. `None` if they
/// are not sure: other code can set the list, or the file does not tell one, which the others would
/// hide. Nor if one is no URL: two variables with several values each would mix or hide them.
fn run_for_each<'t>(
    node: Node<'t>,
    declared: &Declared<'t>,
    types: &DeclaredTypes,
    changed: &HashSet<&str>,
) -> Option<(Node<'t>, Vec<String>)> {
    let code = declared.code;
    let (list, run) = match node.kind() {
        "enhanced_for_statement" => (node.child_by_field_name("value")?, node),
        "method_invocation" if field_text(node, "name", code) == "forEach" => {
            let arguments = named_operands(node.child_by_field_name("arguments")?);
            (node.child_by_field_name("object")?, *arguments.first()?)
        }
        _ => return None,
    };
    let (written, elements) = declared.elements(list)?;
    let is_changed = changed.contains(declared.text(list).trim_start_matches("this."));
    if is_changed || elements.len() > MAX_ELEMENTS || !is_sure(written, list, code, types) {
        return None;
    }
    let texts = elements.into_iter().map(|element| {
        let text = text_of(element, MAX_NAMES, declared, types);
        // The path alone can find what runs on this machine.
        let is_local = |text: &str| text.contains("://localhost") || text.contains("://127.");
        text.filter(|text| text.contains("://") && !is_local(text))
    });
    Some((run, texts.collect::<Option<_>>()?))
}

/// The text of `value`, if the file tells it. `names`: how many can stand between them.
fn text_of(
    value: Node,
    names: usize,
    declared: &Declared,
    types: &DeclaredTypes,
) -> Option<String> {
    match value.kind() {
        "string_literal" => Some(declared.text(value).trim_matches('"').to_string()),
        "binary_expression" => {
            let text = |part| text_of(part, names, declared, types);
            named_operands(value).into_iter().map(text).collect()
        }
        "identifier" | "field_access" if names > 0 => {
            match declared.values(declared.text(value))? {
                [text] if is_sure(*text, value, declared.code, types) => {
                    text_of(*text, names - 1, declared, types)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Does `read` surely see the variable that has `value`? Not one of another method or class, which
/// can inherit one with that name, nor a field that a constructor, the configuration or another class can set.
fn is_sure(value: Node, read: Node, code: &str, types: &DeclaredTypes) -> bool {
    let mut around = std::iter::successors(value.parent(), Node::parent);
    let scope = around.find(|n| n.kind() == "block" || n.kind().ends_with("_body"));
    let mut inside = std::iter::successors(Some(read), Node::parent);
    let class = |n: &Node| Some(*n) == scope || n.kind() == "class_body";
    let is_seen = scope.is_some() && inside.find(class) == scope;
    let holds = |n: &Node| matches!(n.kind(), "variable_declarator" | "assignment_expression");
    let is_set = value.parent().filter(holds).is_some_and(|parent| {
        let name = field_text(parent, "name", code);
        let assigned = field_text(parent, "left", code).trim_start_matches("this.");
        let path = format!("{}.{name}{assigned}", type_path(value, code));
        types.assigned.contains(&path) || types.exposed.contains(&path)
    });
    is_seen && !is_set
}

/// The name of the variable of a loop, or of a lambda with one.
fn variable(run: Node) -> Option<Node> {
    match run.child_by_field_name("parameters") {
        Some(names) if names.kind() != "identifier" => match named_operands(names)[..] {
            [parameter] => bound_name(parameter),
            _ => None,
        },
        name => bound_name(name.unwrap_or(run)),
    }
}

/// Gives the variables in `known` their values where `statements` declare them: behind the marker
/// of the loop or lambda.
fn fill<'k>(
    statements: &mut [Stmt],
    known: &'k HashMap<(u32, u32), (&str, Expr)>,
    current: &mut Option<&'k (&'k str, Expr)>,
) {
    for statement in statements {
        let (first, second) = match statement {
            Stmt::Site { span, .. } => {
                *current = known.get(&(span.start_byte, span.end_byte));
                continue;
            }
            Stmt::Declaration { name, value, .. } => {
                if let Some((_, values)) = current.filter(|(variable, _)| variable == name) {
                    *value = values.clone();
                }
                continue;
            }
            Stmt::If {
                then_branch: first,
                else_branch: second,
                ..
            } => (first, second.as_mut()),
            Stmt::TryCatch {
                try_branch: first,
                catch_branch: second,
            } => (first, Some(second)),
            _ => continue,
        };
        fill(first, known, current);
        fill(second.map_or(&mut [], |second| second), known, current);
    }
}
