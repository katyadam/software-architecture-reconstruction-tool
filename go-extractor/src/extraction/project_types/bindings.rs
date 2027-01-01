//! What a name in a Go function stands for, by its lexical scopes.

use tree_sitter::Node;

use models::source_code::SourceSpan;

use crate::extraction::block_scopes::{self, assigned_pairs, is_scope};
use crate::extraction::endpoint_frameworks::ROUTER_CONSTRUCTORS;
use crate::extraction::shared::{node_text, operands, walk_named};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::extraction) enum Binding<'a> {
    /// `value`: the only one that the variable gets.
    Local {
        value: Option<Node<'a>>,
        datatype: Option<Node<'a>>,
    },
    /// Of a loop over this table: the key (`true`) or the value, and never another one.
    Item(Node<'a>, bool),
    /// Of a closure in the function.
    Closure {
        datatype: Node<'a>,
    },
    /// Of the function declaration itself; no code gives it another value.
    Parameter {
        index: usize,
        datatype: Node<'a>,
    },
    Receiver {
        datatype: Node<'a>,
    },
    /// Not declared in the function.
    Outer,
}

const UNKNOWN: Binding = Binding::Local {
    value: None,
    datatype: None,
};

pub(in crate::extraction) fn binding<'a>(identifier: Node<'a>, code: &str) -> Binding<'a> {
    let name = node_text(identifier, code);
    let mut scope = identifier.parent();
    while let Some(node) = scope {
        match node.kind() {
            "source_file" => return Binding::Outer,
            "function_declaration" | "method_declaration" => return declared(node, name, code),
            "func_literal" => {
                if let Some((_, datatype)) = parameter(node, name, code) {
                    return Binding::Closure { datatype };
                }
            }
            _ => {
                if can_set(node_text(node, code), name)
                    && let Some(local) = local(node, identifier, name, code)
                {
                    return local;
                }
            }
        }
        scope = node.parent();
    }
    Binding::Outer
}

/// `name` as the receiver, a parameter or a result of `function`.
fn declared<'a>(function: Node<'a>, name: &str, code: &str) -> Binding<'a> {
    if let Some((index, datatype)) = parameter(function, name, code) {
        return match assigned_in(function, name, code)[..] {
            [] => Binding::Parameter { index, datatype },
            _ => Binding::Local {
                value: None,
                datatype: Some(datatype),
            },
        };
    }
    let list = |field| function.child_by_field_name(field);
    if let Some((_, datatype)) = list("receiver").and_then(|l| named(l, name, code)) {
        return Binding::Receiver { datatype };
    }
    match list("result").and_then(|l| named(l, name, code)) {
        Some(_) => UNKNOWN,
        None => Binding::Outer,
    }
}

fn parameter<'a>(function: Node<'a>, name: &str, code: &str) -> Option<(usize, Node<'a>)> {
    named(function.child_by_field_name("parameters")?, name, code)
}

/// Position and type of `name` in a parameter list.
pub(super) fn named<'a>(list: Node<'a>, name: &str, code: &str) -> Option<(usize, Node<'a>)> {
    let names = operands(list).into_iter().flat_map(|declaration| {
        let datatype = declaration.child_by_field_name("type");
        let mut names = names(declaration);
        if names.is_empty() {
            // `func(string, int)`
            names.push(declaration);
        }
        names.into_iter().map(move |n| (n, datatype))
    });
    let mut names = names.enumerate();
    let (index, (_, datatype)) = names.find(|(_, (n, _))| node_text(*n, code) == name)?;
    Some((index, datatype?))
}

/// The names that a declaration or parameter gives.
pub(in crate::extraction) fn names(declaration: Node<'_>) -> Vec<Node<'_>> {
    declaration
        .children_by_field_name("name", &mut declaration.walk())
        // The field also holds the commas.
        .filter(Node::is_named)
        .collect()
}

/// `name` as a variable that `scope` itself declares before `user`.
fn local<'a>(scope: Node<'a>, user: Node, name: &str, code: &str) -> Option<Binding<'a>> {
    let mut declared = false;
    let mut values = Vec::new();
    let mut datatype = None;
    let before = operands(scope).into_iter();
    for child in before.take_while(|child| child.end_byte() <= user.start_byte()) {
        match child.kind() {
            "short_var_declaration" if assigns(child, name, code) => {
                declared = true;
                values.push(assigned(child, name, code));
            }
            // The items of a loop, or the types of a switch: more than one value.
            "range_clause" | "receive_statement" if assigns(child, name, code) => {
                return Some(item(child, scope, name, code));
            }
            "for_clause" if operands(child).iter().any(|c| assigns(*c, name, code)) => {
                return Some(UNKNOWN);
            }
            "expression_list" if scope.kind() == "type_switch_statement" => {
                let mut aliases = operands(child).into_iter();
                if aliases.any(|alias| node_text(alias, code) == name) {
                    return Some(UNKNOWN);
                }
            }
            "var_declaration" | "const_declaration" => {
                let Some(spec) = spec(child, name, code) else {
                    continue;
                };
                declared = true;
                datatype = spec.child_by_field_name("type");
                values.extend(
                    spec.child_by_field_name("value")
                        .map(|_| value(spec, name, code)),
                );
            }
            _ => {}
        }
    }
    if !declared {
        return None;
    }
    values.extend(assigned_in(scope, name, code));
    let value = match values[..] {
        [value] => value,
        _ => None,
    };
    Some(Binding::Local { value, datatype })
}

/// `x`, and the bytes that see it, if `x := r.With(auth)` or `x := chi.NewRouter()` is all.
pub(in crate::extraction) fn router_holder(call: Node, code: &str) -> Option<(String, SourceSpan)> {
    let makes_router = |call: Node| {
        let function = call.child_by_field_name("function");
        let f = function.map_or("", |f| node_text(f, code));
        f.ends_with("With") || ROUTER_CONSTRUCTORS.contains(&&*format!("{f}("))
    };
    let declaration = makes_router(call).then(|| call.parent()?.parent())??;
    let mut pairs = assigned_pairs(declaration, code).into_iter();
    let (name, _) = pairs.find(|(_, value)| *value == call)?;
    let scope = std::iter::successors(Some(declaration), Node::parent).find(|n| is_scope(*n))?;
    let seen = SourceSpan::new(call.end_byte() as u32, scope.end_byte() as u32);
    // `x := s` or a loop in a block hides it; closures with a parameter are known.
    let hides =
        |(n, v): (Node, Option<Node>)| node_text(n, code) == name && !v.is_some_and(makes_router);
    let mut is_only = assigned_in(scope, &name, code).is_empty();
    walk_named(scope, &mut |node| {
        let is_parameter = node.kind() == "parameter_declaration";
        is_only &= is_parameter || !block_scopes::declared(node).into_iter().any(hides);
    });
    is_only.then_some((name, seen))
}

/// The variable `name` of a loop in `scope`, or of another statement with several values.
fn item<'a>(clause: Node<'a>, scope: Node<'a>, name: &str, code: &str) -> Binding<'a> {
    let is_loop = clause.kind() == "range_clause" && assigned_in(scope, name, code).is_empty();
    let is_key = targets(clause).first().map(|n| node_text(*n, code)) == Some(name);
    let table = clause.child_by_field_name("right").filter(|_| is_loop);
    table.map_or(UNKNOWN, |table| Binding::Item(table, is_key))
}

/// Whether `text` can declare or assign `name`. Only saves the walk through it.
fn can_set(text: &str, name: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let can_be_set = |(at, _): (usize, &str)| {
        let rest = &text[at + name.len()..];
        let line = || rest.lines().next().unwrap_or_default();
        !rest.starts_with(['.', '(', ')'])
            && !(rest.starts_with(is_word) || text[..at].ends_with(is_word))
            && (line().contains('=') || rest.trim_start().starts_with([',', '/']))
    };
    text.contains("var") || text.contains("const") || text.match_indices(name).any(can_be_set)
}

/// The values that the assignments in `scope` give to `target`, `None` for an unknown one.
pub(in crate::extraction) fn assigned_in<'a>(
    scope: Node<'a>,
    target: &str,
    code: &str,
) -> Vec<Option<Node<'a>>> {
    let mut values = Vec::new();
    if !can_set(node_text(scope, code), target) {
        return values;
    }
    walk_named(scope, &mut |node| {
        // With `:=` a loop or a `select` case declares another variable.
        let is_reused = || node.children(&mut node.walk()).any(|c| c.kind() == "=");
        let is_assignment = match node.kind() {
            "assignment_statement" => true,
            "range_clause" | "receive_statement" => is_reused(),
            _ => false,
        };
        if is_assignment && assigns(node, target, code) {
            let is_plain = node.kind() == "assignment_statement";
            values.push(assigned(node, target, code).filter(|_| is_plain));
        }
    });
    values
}

/// The values that `name.Host = ..` gives in the function, `None` for an unknown one.
pub(in crate::extraction) fn assigned_hosts<'a>(
    name: Node<'a>,
    code: &str,
) -> Vec<Option<Node<'a>>> {
    let mut values = Vec::new();
    let host = format!("{}.Host", node_text(name, code));
    walk_named(enclosing_declaration(name).unwrap_or(name), &mut |node| {
        if node.kind() != "assignment_statement" {
            return;
        }
        let found = targets(node).into_iter();
        let mut found = found.filter(|target| node_text(*target, code) == host);
        let operand = found.next().and_then(|t| t.child_by_field_name("operand"));
        if operand.is_some_and(|o| binding(o, code) == binding(name, code)) {
            values.push(assigned(node, &host, code));
        }
    });
    values
}

/// Whether a call gets `&name`, and so can change the variable.
pub(in crate::extraction) fn is_given_away(name: Node, code: &str) -> bool {
    let mut found = false;
    let pointer = format!("&{}", node_text(name, code));
    walk_named(enclosing_declaration(name).unwrap_or(name), &mut |node| {
        let is_argument = || node.parent().is_some_and(|p| p.kind() == "argument_list");
        if node.kind() == "unary_expression" && node_text(node, code) == pointer && is_argument() {
            let operand = node.child_by_field_name("operand");
            found |= operand.is_some_and(|o| binding(o, code) == binding(name, code));
        }
    });
    found
}

/// The part of a declaration, single or grouped, that declares `name`.
pub(in crate::extraction) fn spec<'a>(
    declaration: Node<'a>,
    name: &str,
    code: &str,
) -> Option<Node<'a>> {
    let children = operands(declaration).into_iter();
    let mut specs = children.flat_map(|child| match child.kind() {
        "var_spec_list" => operands(child),
        _ => vec![child],
    });
    specs.find(|spec| names(*spec).iter().any(|n| node_text(*n, code) == name))
}

/// The value that `spec` gives to `name`.
pub(in crate::extraction) fn value<'a>(spec: Node<'a>, name: &str, code: &str) -> Option<Node<'a>> {
    let at = names(spec)
        .iter()
        .position(|n| node_text(*n, code) == name)?;
    nth(spec.child_by_field_name("value")?, names(spec).len(), at)
}

fn targets(statement: Node<'_>) -> Vec<Node<'_>> {
    let left = statement.child_by_field_name("left");
    left.map(operands).unwrap_or_default()
}

fn assigns(statement: Node, name: &str, code: &str) -> bool {
    let targets = targets(statement);
    targets
        .iter()
        .any(|target| node_text(*target, code) == name)
}

/// The value that an assignment or short declaration gives to `target`, as written.
pub(in crate::extraction) fn assigned<'a>(
    statement: Node<'a>,
    target: &str,
    code: &str,
) -> Option<Node<'a>> {
    let is_plain = statement
        .child_by_field_name("operator")
        .is_none_or(|operator| node_text(operator, code) == "=");
    let targets = targets(statement);
    let at = targets.iter().position(|t| node_text(*t, code) == target)?;
    let right = statement
        .child_by_field_name("right")
        .filter(|_| is_plain)?;
    nth(right, targets.len(), at)
}

/// Value `at` of `count`; a call with several results counts with its first one.
fn nth(list: Node<'_>, count: usize, at: usize) -> Option<Node<'_>> {
    let values = operands(list);
    (values.len() == count || at == 0 && values.len() == 1).then(|| values.get(at).copied())?
}

/// Every use of the variable that has only `value`.
pub(in crate::extraction) fn uses<'a>(value: Node<'a>, code: &str) -> Vec<Node<'a>> {
    let mut uses = Vec::new();
    let names = variable_of(value, code).zip(enclosing_declaration(value));
    let Some((name, function)) = names else {
        return uses;
    };
    let value = pointer_to(value);
    walk_named(function, &mut |node| {
        if node.kind() == "identifier"
            && node_text(node, code) == name
            && matches!(binding(node, code), Binding::Local { value: Some(v), .. } if v == value)
        {
            uses.push(node);
        }
    });
    uses
}

/// `&value`, or `value` itself.
fn pointer_to(value: Node<'_>) -> Node<'_> {
    let parent = value.parent();
    parent
        .filter(|parent| parent.kind() == "unary_expression")
        .unwrap_or(value)
}

/// The variable that is declared with `value`, or a pointer to it, as its value.
fn variable_of<'c>(value: Node, code: &'c str) -> Option<&'c str> {
    let value = pointer_to(value);
    let statement = value.parent()?.parent()?;
    let names = match statement.kind() {
        "short_var_declaration" | "assignment_statement" => targets(statement),
        "var_spec" => names(statement),
        _ => return None,
    };
    let at = operands(value.parent()?).iter().position(|v| *v == value)?;
    let name = names.get(at).filter(|name| name.kind() == "identifier")?;
    Some(node_text(*name, code))
}

/// The function or method declaration around `node`.
pub(in crate::extraction) fn enclosing_declaration(node: Node<'_>) -> Option<Node<'_>> {
    std::iter::successors(Some(node), Node::parent)
        .find(|n| matches!(n.kind(), "function_declaration" | "method_declaration"))
}

/// Name and value of the keyed ones of the elements of a literal.
pub(in crate::extraction) fn fields<'a, 'c>(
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
