//! The Spring HTTP clients that `@Bean` methods make, and which of them a parameter or field gets.

use std::collections::BTreeSet;

use models::{
    ir::{
        ast::Stmt,
        project::TypedFileRecord,
        syntax::{ClientBean, DeclaredTypes, FileRecord},
    },
    placeholders::PropertyScopes,
};
use statix::objects::Env;
use tree_sitter::Node;

use super::{Class, Finder, Names, arguments::text_of, index::counts};
use crate::extraction::{
    enclosing_lookup::get_hashed_node_value,
    endpoints::{
        annotations::{
            annotation_args, first_string_literal, get_annotations_from_modifiers, is_named,
            named_arg,
        },
        declaring_type::type_path,
        spring_data_rest::module::root,
    },
    fields::{descendants, field_text, modifiers},
    spring_values::method_around,
};

const TYPES: &[&str] = &[
    "WebClient",
    "WebClient.Builder",
    "RestClient",
    "RestClient.Builder",
    "RestTemplate",
];

/// A qualifier without a name: it stands for itself.
const LOAD_BALANCED: &str = "@LoadBalanced";

/// Records the beans of a file, and the names of those that its parameters and fields ask for.
pub fn record(nodes: &[Node], code: &str, types: &mut DeclaredTypes) {
    let wanted = ["@Bean", "@Qualifier", LOAD_BALANCED];
    if !wanted.iter().any(|name| code.contains(name)) {
        return;
    }
    for node in nodes {
        let class = field_text(*node, "type", code);
        let is_client = TYPES.contains(&class);
        let Some(modifiers) = is_client.then(|| modifiers(*node)).flatten() else {
            continue;
        };
        let written = get_annotations_from_modifiers(modifiers, code);
        let annotation = |name: &str| written.iter().find(|a| is_named(a, name));
        let qualifier = annotation("@Qualifier")
            .map(|a| first_string_literal(a).unwrap_or_default().to_string())
            .or_else(|| annotation(LOAD_BALANCED).map(|_| LOAD_BALANCED.to_string()));
        if let ("method_declaration", Some(bean)) = (node.kind(), annotation("@Bean")) {
            let mut names = bean_names(bean, field_text(*node, "name", code));
            names.extend(qualifier);
            types.client_beans.push(ClientBean {
                class: class.to_string(),
                names,
                is_primary: annotation("@Primary").is_some(),
                method: returns_once(*node).then(|| get_hashed_node_value(*node, code)),
                users: BTreeSet::new(),
            });
        } else if let Some(qualifier) = qualifier {
            let method = method_around(*node).filter(|_| node.kind() == "formal_parameter");
            let hash = method.map(|m| get_hashed_node_value(m, code));
            let scope = hash.unwrap_or_else(|| type_path(*node, code));
            let declarator = node.child_by_field_name("declarator").unwrap_or(*node);
            let name = field_text(declarator, "name", code).to_string();
            (types.qualifiers.entry(scope).or_default()).insert(name, qualifier);
        }
    }
}

/// Not counted: what a lambda or class in `method` returns.
fn returns_once(method: Node) -> bool {
    let is_body = |n: &Node| matches!(n.kind(), "lambda_expression" | "method_declaration");
    let mut returns = descendants(method);
    returns.retain(|node| {
        let mut around = std::iter::successors(node.parent(), Node::parent);
        node.kind() == "return_statement" && around.find(is_body) == Some(method)
    });
    returns.len() == 1
}

/// The names that the annotation `bean` gives, else that of its `method`.
fn bean_names(bean: &str, method: &str) -> Vec<String> {
    let named = annotation_args(bean)
        .into_iter()
        .filter(|arg| named_arg(arg).is_none_or(|(name, _)| matches!(name, "name" | "value")));
    let named: Vec<_> = named.flat_map(|arg| arg.split(',')).collect();
    if named.is_empty() {
        return vec![method.to_string()];
    }
    let names = named.into_iter().filter_map(first_string_literal);
    names.map(str::to_string).collect()
}

/// Gives the beans the modules that can get them: that of their file, and those that depend on it.
pub fn bind(records: &mut [FileRecord], scopes: &PropertyScopes) {
    for record in records {
        let module = root(&record.file_path).trim_end_matches('/');
        for bean in &mut record.declared_types.client_beans {
            let users = scopes.uses.iter().filter(|(_, used)| used.contains(module));
            let users = users.map(|(user, _)| user.as_str());
            bean.users = users.chain([module]).map(str::to_string).collect();
        }
    }
}

impl<'a> Finder<'a, '_> {
    /// The base urls of the clients that the framework gives the `wanted` names, with their types,
    /// in the method or type `scope` of `class`.
    pub fn injected<'n>(
        &self,
        class: Class<'a>,
        scope: &str,
        wanted: impl Iterator<Item = (&'n str, &'n str)>,
    ) -> Names {
        let clients = wanted.filter(|(_, datatype)| TYPES.contains(datatype));
        let asked = class.0.declared_types.qualifiers.get(scope);
        let texts = clients.filter_map(|(name, datatype)| {
            let qualifier = asked.and_then(|names| names.get(name));
            let (file, bean) = self.bean((class, datatype), name, qualifier)?;
            let text = self.returned(file, bean.method.as_deref()?)?;
            Some((name.to_string(), text))
        });
        texts.collect()
    }

    /// The only bean that a variable `name` of `datatype` can get in the module of `class`.
    fn bean(
        &self,
        (class, datatype): (Class<'a>, &str),
        name: &str,
        qualifier: Option<&String>,
    ) -> Option<(&'a TypedFileRecord, &'a ClientBean)> {
        let module = root(&class.0.file_path).trim_end_matches('/');
        let files = self.objects.files.iter();
        let beans = files.flat_map(|f| f.declared_types.client_beans.iter().map(move |b| (f, b)));
        let beans = beans.filter(|(file, bean)| {
            bean.class == datatype && bean.users.contains(module) && counts(file, class.0)
        });
        let mut beans: Vec<_> = beans.collect();
        if let Some(qualifier) = qualifier {
            beans.retain(|(_, bean)| bean.names.contains(qualifier));
        } else if beans.iter().any(|(_, bean)| bean.is_primary) {
            beans.retain(|(_, bean)| bean.is_primary);
        } else if beans.len() > 1 {
            beans.retain(|(_, bean)| bean.names.iter().any(|n| n == name));
        }
        beans.pop().filter(|_| beans.is_empty())
    }

    /// The text that the method `hash` returns at its end.
    fn returned(&self, file: &'a TypedFileRecord, hash: &str) -> Option<String> {
        let function = self.evaluate.function(file, hash)?;
        let mut statements = function.ast.statements.iter().rev();
        let returned = statements.find_map(|s| match s {
            Stmt::Return(value) => Some(value),
            _ => None,
        })?;
        let names = self.evaluate.names_at(file, &function, None, &Env::new());
        text_of(&self.evaluate.value(file, returned, &names))
    }
}
