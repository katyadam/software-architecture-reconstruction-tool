//! What the variables of a file hold, also the elements of lists.

use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
};

use models::source_code::SourceSpan;
use statix::util::named_operands;
use tree_sitter::{Node, Tree};

use crate::extraction::fields::{
    assigned_target, bound_name, descendants, field_text, has_annotation, has_modifier,
};

/// By name of the variable, `None` if not all its values are known.
type Values<'t> = HashMap<&'t str, Option<Vec<Node<'t>>>>;

/// The name of the element of a loop, and the source texts that it stands for.
pub(in crate::extraction) type Loop<'t> = (&'t str, Vec<&'t str>);

pub(in crate::extraction) struct Declared<'t> {
    root: Node<'t>,
    pub code: &'t str,
    values: OnceCell<Values<'t>>,
    /// By the id of the node.
    loops: OnceCell<HashMap<usize, Loop<'t>>>,
}

impl<'t> Declared<'t> {
    pub fn new(tree: &'t Tree, code: &'t str) -> Self {
        Self {
            root: tree.root_node(),
            code,
            values: OnceCell::new(),
            loops: OnceCell::new(),
        }
    }

    /// The values that the file gives the variables called `name`.
    pub fn values(&self, name: &str) -> Option<&[Node<'t>]> {
        let values = self.values.get_or_init(|| self.all_values());
        values.get(name.trim_start_matches("this."))?.as_deref()
    }

    fn all_values(&self) -> Values<'t> {
        let mut values = Values::new();
        for node in descendants(self.root) {
            let Some(target) = assigned_target(node).or_else(|| bound_name(node)) else {
                continue;
            };
            let target = self.text(target).trim_start_matches("this.");
            let name = target.split('[').next().unwrap_or(target);
            // An annotation or, for `String... keys`, a caller gives the value.
            let is_given = |parent: Node| {
                parent.kind() == "spread_parameter" || has_annotation(parent, self.code, |_| true)
            };
            let is_given = node.parent().is_some_and(is_given);
            let value = match node.kind() {
                "variable_declarator" if !is_given => "value",
                "assignment_expression" if field_text(node, "operator", self.code) == "=" => {
                    "right"
                }
                _ => "",
            };
            let known = values.entry(name).or_insert(Some(vec![]));
            match known {
                Some(known) if name == target && !value.is_empty() => {
                    known.extend(node.child_by_field_name(value));
                }
                _ => *known = None,
            }
        }
        values
    }

    pub fn text(&self, node: Node) -> &'t str {
        &self.code[node.byte_range()]
    }

    pub fn node_at(&self, span: &SourceSpan) -> Option<Node<'t>> {
        let (start, end) = (span.start_byte as usize, span.end_byte as usize);
        self.root.descendant_for_byte_range(start, end)
    }

    /// The names of the elements in the loops around the call at `span`, with the source texts of
    /// these if they are known.
    pub fn loops_around(&self, span: &SourceSpan) -> Vec<&Loop<'t>> {
        let around = std::iter::successors(self.node_at(span), Node::parent);
        let around = around.take_while(|n| n.kind() != "class_body");
        let loops = self.loops.get_or_init(|| self.all_loops());
        around.filter_map(|node| loops.get(&node.id())).collect()
    }

    fn all_loops(&self) -> HashMap<usize, Loop<'t>> {
        let nodes = descendants(self.root);
        let mut declared = HashMap::<_, Vec<_>>::new();
        for node in nodes.iter().filter(|n| n.kind() == "variable_declarator") {
            let name = field_text(*node, "name", self.code);
            declared.entry(name).or_default().push(*node);
        }
        let declaration = |list| self.declaration(list, &declared);
        let changed = nodes.iter().filter_map(|n| changed_list(*n, self.code));
        let changed = HashSet::<_>::from_iter(changed.filter_map(declaration));
        let known = nodes.iter().filter_map(|node| {
            let (list, body) = body_for_each(*node, self.code)?;
            let name = self.text(variable(body)?);
            let (_, elements) = self.elements(list)?;
            let mut assigned = descendants(body).into_iter().filter_map(assigned_target);
            let is_changed = declaration(list).is_some_and(|list| changed.contains(&list));
            let is_sure = !is_changed && !assigned.any(|target| self.text(target) == name);
            is_sure.then(|| (node.id(), (name, self.texts(elements))))
        });
        known.collect()
    }

    /// The one of `declared`, all by name, that `read` names: in the nearest scope, or in the type `X` of `X.list`.
    fn declaration(&self, read: Node, declared: &HashMap<&str, Vec<Node<'t>>>) -> Option<Node<'t>> {
        let text = self.text(read);
        let (object, name) = text.rsplit_once('.').unwrap_or(("", text));
        let scopes = declared.get(name)?.iter().filter_map(|declarator| {
            let scope = declarator.parent()?.parent()?;
            let range = scope.byte_range();
            let is_seen = match object {
                "" | "this" => range.contains(&read.start_byte()),
                _ => field_text(scope.parent()?, "name", self.code) == object,
            };
            is_seen.then_some((range.len(), *declarator))
        });
        scopes
            .min_by_key(|(size, _)| *size)
            .map(|(_, declarator)| declarator)
    }

    /// The source texts of `elements`, or of those of an array that stands alone, as in `List.of(ARRAY)`.
    fn texts(&self, mut elements: Vec<Node<'t>>) -> Vec<&'t str> {
        if let [array] = elements[..]
            && let Some((written, inner)) = self.elements(array)
            && written.kind().starts_with("array")
        {
            elements = inner;
        }
        elements.into_iter().map(|e| self.text(e)).collect()
    }

    /// The source text of the constant or local variable `name` that the call at `span` sees.
    pub fn constant(&self, name: &str, span: &SourceSpan) -> Option<&'t str> {
        let [value] = self.values(name)? else {
            return None;
        };
        let declared = value.parent()?.parent()?;
        let is_fixed = declared.kind() != "field_declaration" || has_modifier(declared, "final");
        let scope = declared.parent()?.byte_range();
        (is_fixed && scope.contains(&(span.start_byte as usize))).then(|| self.text(*value))
    }

    /// The elements of `list`, and where they are written. It is an array, a call that makes a list, or
    /// a variable that only ever holds one of them.
    pub fn elements(&self, list: Node<'t>) -> Option<(Node<'t>, Vec<Node<'t>>)> {
        let list = match self.values(self.text(list)) {
            Some([value]) => *value,
            _ => list,
        };
        let [class, method] = ["object", "name"].map(|field| field_text(list, field, self.code));
        let items = match (list.kind(), class.rsplit('.').next(), method) {
            ("array_initializer", ..) => list,
            ("array_creation_expression", ..) => list.child_by_field_name("value")?,
            (_, Some("List" | "Set"), "of") | (_, Some("Arrays"), "asList") => {
                list.child_by_field_name("arguments")?
            }
            _ => return None,
        };
        Some((list, named_operands(items)))
    }
}

/// `list` of `list.set(0, x)`: only that changes a list with a fixed number of elements.
// ponytail: a method that gets the list can change it; that needs a look at what it does.
pub(super) fn changed_list<'t>(node: Node<'t>, code: &str) -> Option<Node<'t>> {
    let arguments = named_operands(node.child_by_field_name("arguments")?);
    // Not `text.replaceAll("a", "b")`.
    let change = (field_text(node, "name", code), arguments.len());
    let object = node.child_by_field_name("object");
    object.filter(|_| matches!(change, ("set", 2) | ("replaceAll", 1)))
}

/// The list that `node` runs over, and the loop or lambda that it runs for each element.
pub(super) fn body_for_each<'t>(node: Node<'t>, code: &str) -> Option<(Node<'t>, Node<'t>)> {
    match node.kind() {
        "enhanced_for_statement" => Some((node.child_by_field_name("value")?, node)),
        "method_invocation" if field_text(node, "name", code) == "forEach" => {
            let arguments = named_operands(node.child_by_field_name("arguments")?);
            Some((node.child_by_field_name("object")?, *arguments.first()?))
        }
        _ => None,
    }
}

/// The name of the variable of a loop, or of a lambda with one.
pub(super) fn variable(run: Node) -> Option<Node> {
    match run.child_by_field_name("parameters") {
        Some(names) if names.kind() != "identifier" => match named_operands(names)[..] {
            [parameter] => bound_name(parameter),
            _ => None,
        },
        name => bound_name(name.unwrap_or(run)),
    }
}
