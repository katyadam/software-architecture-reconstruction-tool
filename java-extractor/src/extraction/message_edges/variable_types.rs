//! The imported types that the variables of a Java file are declared with.

use std::collections::HashMap;

use models::CallStatement;
use tree_sitter::Node;

use crate::{
    extraction::enclosing_lookup::{get_enclosing_node_by_kind, get_hashed_node_value},
    parsing::calls::split_receiver_and_name,
};

const JAVA_THIS_PREFIX: &str = "this.";
const JAVA_VAR_TYPE: &str = "var";
const JAVA_IMPORT_NODE: &str = "import_declaration";
const JAVA_FIELD_DECLARATION_NODE: &str = "field_declaration";
const JAVA_CONSTANT_DECLARATION_NODE: &str = "constant_declaration";
const JAVA_LOCAL_VARIABLE_DECLARATION_NODE: &str = "local_variable_declaration";
const JAVA_FORMAL_PARAMETER_NODE: &str = "formal_parameter";
const JAVA_VARIABLE_DECLARATOR_NODE: &str = "variable_declarator";
const JAVA_OBJECT_CREATION_NODE: &str = "object_creation_expression";
/// Same order as the call extractor uses to find a call's enclosing function,
/// so a declaration's scope hash matches `CallStatement::enclosing_function_hash`.
const JAVA_FUNCTION_SCOPE_NODES: &[&str] = &["method_declaration", "constructor_declaration"];

/// Imports and variable declarations of one Java file.
#[derive(Default)]
pub(super) struct DeclaredTypes {
    /// Imported names without `import`, `static` and `;`, e.g.
    /// `org.springframework.kafka.core.KafkaTemplate` or `org.apache.kafka.clients.producer.*`.
    imports: Vec<String>,
    /// Variable name to its declarations: the enclosing function's hash
    /// (`None` for fields) and the declared type.
    variables: HashMap<String, Vec<(Option<String>, String)>>,
}

impl DeclaredTypes {
    pub fn from_code(code: &str) -> Self {
        let mut parser = tree_sitter::Parser::new();
        if parser
            .set_language(&tree_sitter_java::LANGUAGE.into())
            .is_err()
        {
            return Self::default();
        }
        let Some(tree) = parser.parse(code, None) else {
            return Self::default();
        };
        Self::from_tree(tree.root_node(), code)
    }

    pub fn from_tree(root: Node, code: &str) -> Self {
        let mut declared = Self::default();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            declared.collect(node, code);
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor));
        }
        declared
    }

    fn collect(&mut self, node: Node, code: &str) {
        let text = |n: Node| code[n.start_byte()..n.end_byte()].to_string();
        match node.kind() {
            JAVA_IMPORT_NODE => {
                let import = text(node);
                let import = import
                    .trim()
                    .trim_start_matches("import")
                    .trim_start()
                    .trim_start_matches("static")
                    .trim_end_matches(';');
                self.imports
                    .push(statix::strings::normalize_whitespace(import).replace(' ', ""));
            }
            JAVA_FIELD_DECLARATION_NODE
            | JAVA_CONSTANT_DECLARATION_NODE
            | JAVA_LOCAL_VARIABLE_DECLARATION_NODE => {
                self.collect_declared(node, code);
            }
            JAVA_FORMAL_PARAMETER_NODE => {
                if let (Some(type_node), Some(name)) = (
                    node.child_by_field_name("type"),
                    node.child_by_field_name("name"),
                ) {
                    self.variables
                        .entry(text(name))
                        .or_default()
                        .push((function_scope_hash(node, code), text(type_node)));
                }
            }
            _ => {}
        }
    }

    /// The variables of the field or local declaration `node`.
    fn collect_declared(&mut self, node: Node, code: &str) {
        let text = |n: Node| code[n.byte_range()].to_string();
        let Some(type_node) = node.child_by_field_name("type") else {
            return;
        };
        let scope = (node.kind() == JAVA_LOCAL_VARIABLE_DECLARATION_NODE)
            .then(|| function_scope_hash(node, code))
            .flatten();
        let mut cursor = node.walk();
        for declarator in node
            .named_children(&mut cursor)
            .filter(|n| n.kind() == JAVA_VARIABLE_DECLARATOR_NODE)
        {
            let Some(name) = declarator.child_by_field_name("name") else {
                continue;
            };
            let mut declared_type = text(type_node);
            if declared_type == JAVA_VAR_TYPE {
                // `var p = new KafkaProducer<>(props)`: take the constructed type.
                match declarator
                    .child_by_field_name("value")
                    .filter(|v| v.kind() == JAVA_OBJECT_CREATION_NODE)
                    .and_then(|v| v.child_by_field_name("type"))
                {
                    Some(created) => declared_type = text(created),
                    None => continue,
                }
            }
            self.variables
                .entry(text(name))
                .or_default()
                .push((scope.clone(), declared_type));
        }
    }

    /// Types the call's receiver is declared with.
    pub fn receiver_types(&self, call: &CallStatement) -> Vec<&str> {
        let Some((receiver, _)) = split_receiver_and_name(&call.function_name) else {
            return Vec::new();
        };
        self.variable_types(receiver, call.enclosing_function_hash.as_deref())
    }

    /// Types `variable` is declared with. Parameters and locals of the function with the hash
    /// `scope` shadow fields; what is not a plain variable (`a.b`, `get()`) has no declared type
    /// here.
    pub fn variable_types(&self, variable: &str, scope: Option<&str>) -> Vec<&str> {
        let variable = variable.strip_prefix(JAVA_THIS_PREFIX).unwrap_or(variable);
        let Some(declarations) = self.variables.get(variable) else {
            return Vec::new();
        };
        let in_scope = |scope: Option<&str>| -> Vec<&str> {
            declarations
                .iter()
                .filter(|(s, _)| s.as_deref() == scope)
                .map(|(_, t)| t.as_str())
                .collect()
        };
        let local = match scope {
            Some(hash) => in_scope(Some(hash)),
            None => Vec::new(),
        };
        if local.is_empty() {
            in_scope(None)
        } else {
            local
        }
    }

    /// Is `method` imported from one of `classes` under `package`, alone or with `*`?
    pub fn static_import(&self, method: &str, classes: &[&str], package: &str) -> bool {
        self.imports.iter().any(|import| {
            import.rsplit_once('.').is_some_and(|(class, name)| {
                (name == method || name == "*")
                    && class.starts_with(package)
                    && classes.iter().any(|c| class.rsplit('.').next() == Some(*c))
            })
        })
    }

    /// True when `type_name` (simple or qualified, generics allowed) names one
    /// of `types` (simple name, package) from its package.
    pub fn names_one_of(&self, type_name: &str, types: &[(&str, &str)]) -> bool {
        let base = type_name.split('<').next().unwrap_or(type_name).trim();
        let (qualifier, simple) = match base.rsplit_once('.') {
            Some((qualifier, simple)) => (Some(qualifier), simple),
            None => (None, base),
        };
        types
            .iter()
            .filter(|(name, _)| *name == simple)
            .any(|(_, package)| match qualifier {
                Some(qualifier) => qualifier.starts_with(package),
                None => self.imports_from(simple, package),
            })
    }

    /// True when the file's imports bind `simple` to a class under `package`:
    /// an exact import from it, or a wildcard import of a package under it
    /// with no exact import of `simple` from elsewhere.
    fn imports_from(&self, simple: &str, package: &str) -> bool {
        let suffix = format!(".{simple}");
        let mut exact = self
            .imports
            .iter()
            .filter_map(|import| import.strip_suffix(&suffix));
        match exact.next() {
            Some(first) => first.starts_with(package) || exact.any(|p| p.starts_with(package)),
            None => self.imports.iter().any(|import| {
                import
                    .strip_suffix(".*")
                    .is_some_and(|p| p.starts_with(package))
            }),
        }
    }
}

/// Hash of the method (else constructor) enclosing `node`, matching how the
/// call extractor computes `CallStatement::enclosing_function_hash`.
pub(super) fn function_scope_hash(node: Node, code: &str) -> Option<String> {
    JAVA_FUNCTION_SCOPE_NODES
        .iter()
        .find_map(|kind| get_enclosing_node_by_kind(node, kind))
        .map(|n| get_hashed_node_value(n, code))
}
