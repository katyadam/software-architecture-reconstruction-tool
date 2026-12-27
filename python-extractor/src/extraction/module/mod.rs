//! Synthesize a `<module>` [`ParsedCallable`] from a Python file's top-level
//! statements so that the symbolic evaluator can propagate module-level
//! assignments the same way it propagates function-local ones.

use models::{
    Callable, Namespace, ParsedCallable,
    ir::{ast::Stmt, project::TypedFileRecord},
};
use statix::python::parser::parse_python_module_body;
use tree_sitter::{Node, Tree};

pub const MODULE_CALLABLE_NAME: &str = "<module>()";

/// Hash of the `<module>` callable of a file.
pub fn module_hash(file_name: &str) -> String {
    statix::strings::hash_text(file_name)
}

/// The code of the module itself.
pub(crate) fn module_of(file: &TypedFileRecord) -> Option<&ParsedCallable> {
    let mut callables = file.callables.iter();
    callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME)
}

/// Build the `<module>` synthetic callable for a Python file.
///
/// The callable's AST contains every top-level statement the evaluator can reason
/// about (assignments, declarations, `if`, `try`), mirroring the shape produced
/// for real function bodies. Every module callable carries a `None` return type
/// so its mangled key is stable across `build_file_local_callables` call sites.
pub fn build_module_callable(tree: &Tree, code: &str, file_name: &str) -> ParsedCallable {
    let mut ast = parse_python_module_body(tree.root_node(), code);
    ast.statements
        .extend(bound_before_star(tree.root_node(), code).map(Stmt::Unread));

    let metadata = Callable {
        name: MODULE_CALLABLE_NAME.to_string(),
        signature: format!("module:{file_name}/{MODULE_CALLABLE_NAME}"),
        namespace: Namespace::Module(file_name.to_string()),
        parameters: vec![],
        return_type: None,
        is_async: false,
        is_constructor: false,
        hash: module_hash(file_name),
        file_path: file_name.to_string(),
    };

    ParsedCallable { metadata, ast }
}

/// Names that the module assigns before its last `from x import *`, which can replace them.
fn bound_before_star<'c>(root: Node, code: &'c str) -> impl Iterator<Item = String> + 'c {
    let statements: Vec<Node> = root.named_children(&mut root.walk()).collect();
    let star = statements
        .iter()
        .rposition(|statement| has_star(*statement));
    let before = &statements[..star.unwrap_or(0)];
    // The one name that no star import replaces.
    let is_all = |name: &std::ops::Range<usize>| &code[name.clone()] == "__all__";
    let names: Vec<_> = before
        .iter()
        .filter(|statement| statement.kind() == "expression_statement")
        .filter_map(|statement| statement.named_child(0)?.child_by_field_name("left"))
        .filter(|target| target.kind() == "identifier")
        .map(|target| target.byte_range())
        .filter(|name| !is_all(name))
        .collect();
    names.into_iter().map(|name| code[name].to_string())
}

pub(crate) fn has_star(node: Node) -> bool {
    match node.kind() {
        "wildcard_import" => true,
        "function_definition" | "class_definition" | "expression_statement" => false,
        _ => node.named_children(&mut node.walk()).any(has_star),
    }
}
