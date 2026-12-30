//! The elements of known lists, given to the code that runs for each: the body of a loop, or a lambda
//! as in `LIST.forEach(url -> rest.delete(url))`.

use std::collections::HashMap;

use models::{
    ParsedCallable,
    ir::{
        ast::{Expr, Stmt},
        syntax::DeclaredTypes,
    },
};
use statix::util::named_operands;
use tree_sitter::{Node, Tree};

use super::declared_values::Declared;
use crate::extraction::{
    endpoints::declaring_type::type_path,
    fields::{bound_name, descendants, field_text},
};

/// Methods that run their argument for each element.
const EACH: &[&str] = &["flatMap", "forEach", "forEachOrdered", "map", "peek"];

/// Longest list whose elements are read.
const MAX_ELEMENTS: usize = 32;

/// Longest chain of names that an element is read through.
const MAX_NAMES: usize = 2;

/// Gives the variables of the loops and lambdas in `callables`, all of the file of `tree`, a value
/// from each element.
pub(in crate::extraction) fn pass(
    tree: &Tree,
    code: &str,
    types: &DeclaredTypes,
    callables: &mut [ParsedCallable],
) {
    let declared = Declared::new(tree, code);
    let nodes = descendants(tree.root_node());
    if nodes.iter().any(|node| chooses_method(*node, code)) {
        return;
    }
    let known = nodes.into_iter().filter_map(|node| {
        let (run, texts) = run_for_each(node, &declared, types)?;
        let name = declared.text(variable(run)?);
        let vals = texts.into_iter().map(Expr::Literal).collect();
        let span = (run.start_byte() as u32, run.end_byte() as u32);
        Some((span, (name, Expr::Joined { vals })))
    });
    let known: HashMap<_, _> = known.collect();
    if !known.is_empty() {
        for ParsedCallable { ast, .. } in callables {
            fill(&mut ast.statements, &known, &mut None);
        }
    }
}

/// The loop or lambda that `node` runs for each element of a list, with their texts. `None` if they
/// are not sure: other code can set the list, or the file does not tell one, which the others would
/// hide. Nor if one is no URL: two variables with several values each would mix or hide them.
fn run_for_each<'t>(
    node: Node<'t>,
    declared: &Declared<'t>,
    types: &DeclaredTypes,
) -> Option<(Node<'t>, Vec<String>)> {
    let code = declared.code;
    let (list, run) = match node.kind() {
        "enhanced_for_statement" => (node.child_by_field_name("value")?, node),
        "method_invocation" if EACH.contains(&field_text(node, "name", code)) => {
            let arguments = named_operands(node.child_by_field_name("arguments")?);
            (node.child_by_field_name("object")?, *arguments.first()?)
        }
        _ => return None,
    };
    let (written, elements) = declared.elements(list)?;
    if elements.len() > MAX_ELEMENTS || !is_sure(written, list, code, types) {
        return None;
    }
    let texts = elements.into_iter().map(|element| {
        let text = text_of(element, MAX_NAMES, declared, types);
        text.filter(|text| text.contains("://"))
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
            let operands = named_operands(value).into_iter();
            operands
                .map(|o| text_of(o, names, declared, types))
                .collect()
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

/// Does `read` surely see the variable that has `value`? Not one of another method or class, nor a
/// field that a constructor, the configuration or another class can set.
fn is_sure(value: Node, read: Node, code: &str, types: &DeclaredTypes) -> bool {
    let mut around = std::iter::successors(value.parent(), Node::parent);
    let scope = around.find(|n| n.kind() == "block" || n.kind().ends_with("_body"));
    let is_seen = scope.is_some_and(|scope| scope.byte_range().contains(&read.start_byte()));
    let holds = |n: &Node| matches!(n.kind(), "variable_declarator" | "assignment_expression");
    let is_set = value.parent().filter(holds).is_some_and(|parent| {
        let name = field_text(parent, "name", code);
        let assigned = field_text(parent, "left", code).trim_start_matches("this.");
        let path = format!("{}.{name}{assigned}", type_path(value, code));
        types.assigned.contains(&path) || types.exposed.contains(&path)
    });
    is_seen && !is_set
}

/// Does the code choose an HTTP method at `node`? Which URL has which method would not be known, so
/// the calls would get lost.
// ponytail: not seen if a method in another file chooses it.
fn chooses_method(node: Node, code: &str) -> bool {
    let text = &code[node.byte_range()];
    match node.kind() {
        "type_identifier" => text == "HttpMethod",
        "method_invocation" => field_text(node, "object", code).ends_with("HttpMethod"),
        "ternary_expression" | "switch_expression" => text.contains("HttpMethod"),
        _ => false,
    }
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
