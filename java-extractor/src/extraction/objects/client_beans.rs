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
    fields::{field_text, modifiers},
    spring_values::method_around,
};

const TYPES: &[&str] = &[
    "WebClient",
    "WebClient.Builder",
    "RestClient",
    "RestClient.Builder",
    "RestTemplate",
];

/// Annotations that name the bean a variable gets.
const QUALIFIERS: &[&str] = &["@Qualifier", "@Named"];
/// Without a name: it stands for itself.
const LOAD_BALANCED: &str = "@LoadBalanced";

/// Records the beans of a file, and the names of those that its parameters and fields ask for.
pub fn record(nodes: &[Node], code: &str, types: &mut DeclaredTypes) {
    let mut wanted = QUALIFIERS.iter().chain(&["@Bean", LOAD_BALANCED]);
    if !wanted.any(|name| code.contains(name)) {
        return;
    }
    for node in nodes {
        let class = field_text(*node, "type", code);
        let Some(modifiers) = modifiers(*node).filter(|_| TYPES.contains(&class)) else {
            continue;
        };
        let written = get_annotations_from_modifiers(modifiers, code);
        let annotation = |name: &str| written.iter().find(|a| is_named(a, name));
        let qualifier = QUALIFIERS.iter().find_map(|name| annotation(name));
        let qualifier = qualifier
            .map(|a| first_string_literal(a).unwrap_or_default().to_string())
            .or_else(|| annotation(LOAD_BALANCED).map(|_| LOAD_BALANCED.to_string()));
        if let ("method_declaration", Some(bean)) = (node.kind(), annotation("@Bean")) {
            let mut names = bean_names(bean, field_text(*node, "name", code));
            names.extend(qualifier);
            types.client_beans.push(ClientBean {
                class: class.to_string(),
                names,
                is_primary: annotation("@Primary").is_some(),
                method: get_hashed_node_value(*node, code),
                users: BTreeSet::new(),
            });
        } else if let Some(qualifier) = qualifier {
            let method = method_around(*node).filter(|_| node.kind() == "formal_parameter");
            let hash = method.map(|m| get_hashed_node_value(m, code));
            let scope = hash.unwrap_or_else(|| type_path(*node, code));
            let declarator = node.child_by_field_name("declarator").unwrap_or(*node);
            let name = field_text(declarator, "name", code).to_string();
            let names = types.qualifiers.entry(scope).or_default();
            names.insert(name, qualifier);
        }
    }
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

/// Gives the beans the modules that have the one of their file as a library.
pub fn bind(records: &mut [FileRecord], scopes: &PropertyScopes) {
    for record in records {
        let module = root(&record.file_path);
        for bean in &mut record.declared_types.client_beans {
            let users = scopes.uses.iter().filter(|(_, used)| used.contains(module));
            bean.users = users.map(|(user, _)| user.clone()).collect();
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
            Some((name.to_string(), self.returned(file, &bean.method)?))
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
        let module = root(&class.0.file_path);
        let files = self.objects.files.iter();
        let beans = files.flat_map(|f| f.declared_types.client_beans.iter().map(move |b| (f, b)));
        let beans = beans.filter(|(file, bean)| {
            let is_seen = root(&file.file_path) == module || bean.users.contains(module);
            bean.class == datatype && is_seen && counts(file, class.0)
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

    /// The text that the method `hash` returns, if it has no branches.
    fn returned(&self, file: &'a TypedFileRecord, hash: &str) -> Option<String> {
        let function = self.evaluate.function(file, hash)?;
        let statements = &function.ast.statements;
        let is_branch = |s: &Stmt| matches!(s, Stmt::If { .. } | Stmt::TryCatch { .. });
        let returned = statements.iter().find_map(|s| match s {
            Stmt::Return(value) => Some(value),
            _ => None,
        });
        let returned = returned.filter(|_| !statements.iter().any(is_branch))?;
        let names = self.evaluate.names_at(file, &function, None, &Env::new());
        text_of(&self.evaluate.value(file, returned, &names))
    }
}
