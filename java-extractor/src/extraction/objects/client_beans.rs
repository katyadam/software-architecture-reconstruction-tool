//! The Spring HTTP clients, queues and exchanges that `@Bean` methods make, and which of them a parameter or field gets.

use std::collections::BTreeSet;

use models::{
    ir::{
        ast::Stmt,
        project::TypedFileRecord,
        syntax::{ClientBean, DeclaredTypes, FileRecord},
    },
    placeholders::PropertyScopes,
};
use statix::{java::client_bases::CLIENTS, objects::Env};
use tree_sitter::Node;

use super::{Class, Finder, Names, Objects, arguments::text_of, index::counts};
use crate::extraction::{
    calls::targets::last_part,
    enclosing_lookup::get_hashed_node_value,
    endpoints::{
        annotations::{
            annotation_args, first_string_literal, get_annotations_from_modifiers, is_named,
            named_arg,
        },
        declaring_type::type_path,
        spring_data_rest::module::root,
    },
    fields::{HARMLESS, descendants, field_text, modifiers},
    message_edges::rabbitmq::spring::declarations::made,
    spring_values::method_around,
};

/// Annotations that can name a bean. Any other one stands for itself, like `@LoadBalanced`.
const NAMING: &[&str] = &["@Qualifier", "@Named", "@Resource"];
const NO_QUALIFIERS: &[&str] = &["@Autowired", "@Inject", "@Lazy"];

fn is_client(datatype: &str) -> bool {
    datatype == "RestTemplate" || CLIENTS.contains(&datatype.trim_end_matches(".Builder"))
}

/// The queues and exchanges of Spring AMQP.
const AMQP: &str = "Queue AnonymousQueue CustomExchange DirectExchange FanoutExchange HeadersExchange TopicExchange Exchange AbstractExchange Declarable";

/// Is `datatype`, with or without its package, one of `kinds`?
fn is_of(kinds: &str, datatype: &str) -> bool {
    kinds.split(' ').any(|kind| kind == last_part(datatype))
}

/// Records the beans of a file, and what its parameters and fields ask of theirs.
pub fn record(nodes: &[Node], code: &str, types: &mut DeclaredTypes) {
    for node in nodes {
        let class = field_text(*node, "type", code);
        let is_bean = is_client(class) || is_of(AMQP, class);
        let Some(modifiers) = is_bean.then(|| modifiers(*node)).flatten() else {
            continue;
        };
        let mut written = get_annotations_from_modifiers(modifiers, code);
        written.retain(|a| !HARMLESS.iter().any(|name| is_named(a, name)));
        let asked: Vec<_> = written.iter().filter_map(|a| qualifier(a)).collect();
        let bean = written.iter().find(|a| is_named(a, "@Bean"));
        let is_variable = matches!(node.kind(), "formal_parameter" | "field_declaration");
        if let ("method_declaration", Some(bean)) = (node.kind(), bean) {
            let names = bean_names(bean, field_text(*node, "name", code)).into_iter();
            types.client_beans.push(ClientBean {
                class: class.to_string(),
                names: names.chain(asked).collect(),
                method: returned(*node)
                    .filter(|value| is_client(class) || made(&code[value.byte_range()]).is_some())
                    .map(|_| get_hashed_node_value(*node, code)),
                users: BTreeSet::new(),
            });
        } else if is_variable && !written.is_empty() {
            let method = method_around(*node).filter(|_| node.kind() == "formal_parameter");
            let hash = method.map(|m| get_hashed_node_value(m, code));
            let scope = hash.unwrap_or_else(|| type_path(*node, code));
            let variables = types.qualifiers.entry(scope).or_default();
            // A field has its names in declarators.
            let mut cursor = node.walk();
            let declarators = node.children_by_field_name("declarator", &mut cursor);
            for named in declarators.chain([*node]) {
                variables.insert(field_text(named, "name", code).to_string(), asked.clone());
            }
        }
    }
}

fn qualifier(annotation: &str) -> Option<String> {
    let is_one_of = |names: &[&str]| names.iter().any(|name| is_named(annotation, name));
    let name = first_string_literal(annotation).filter(|_| is_one_of(NAMING));
    (!is_one_of(NO_QUALIFIERS)).then(|| name.unwrap_or(annotation).to_string())
}

/// The value that `method` returns, if there is one `return`. Not counted: what a lambda or class in it
/// returns.
fn returned(method: Node) -> Option<Node> {
    let is_body = |n: &Node| matches!(n.kind(), "lambda_expression" | "method_declaration");
    let mut returns = descendants(method);
    returns.retain(|node| {
        let mut around = std::iter::successors(node.parent(), Node::parent);
        node.kind() == "return_statement" && around.find(is_body) == Some(method)
    });
    returns.pop().filter(|_| returns.is_empty())?.named_child(0)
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
            let users = users.map(|(user, _)| user.clone());
            bean.users = users.chain([module.to_string()]).collect();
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
        let asked = class.0.declared_types.qualifiers.get(scope);
        let clients = wanted.filter(|(_, datatype)| is_client(datatype));
        let texts = clients.filter_map(|(name, datatype)| {
            let asked = asked.and_then(|names| names.get(name));
            let (files, asked) = (self.objects.files, asked.map_or(&[][..], |a| a));
            let (file, bean) = Objects::bean(files, (class.0, datatype), name, asked)?;
            let text = self.returned(file, bean.method.as_deref()?)?;
            Some((name.to_string(), text))
        });
        texts.collect()
    }
}

impl<'a> Objects<'a> {
    /// The only bean that a variable `name` of `datatype` can get in the module of `reader`.
    /// It can be of a subclass, like `TopicExchange`, and the one of that name can have a wider type.
    pub fn bean(
        files: &'a [TypedFileRecord],
        (reader, datatype): (&TypedFileRecord, &str),
        name: &str,
        asked: &[String],
    ) -> Option<(&'a TypedFileRecord, &'a ClientBean)> {
        let module = root(&reader.file_path).trim_end_matches('/');
        let files = files.iter();
        let beans = files.flat_map(|f| f.declared_types.client_beans.iter().map(move |b| (f, b)));
        let beans = beans.filter(|(file, bean)| {
            let is_wider = is_of("Exchange AbstractExchange Declarable", &bean.class);
            let is_own = is_wider && is_of(AMQP, datatype) && bean.names.iter().any(|n| n == name);
            let is_of_type = bean.class.ends_with(datatype) || is_own;
            is_of_type && bean.users.contains(module) && counts(file, reader)
        });
        let mut beans: Vec<_> = beans.collect();
        let is_primary = |bean: &ClientBean| bean.names.iter().any(|name| name == "@Primary");
        beans.retain(|(_, bean)| asked.iter().all(|name| bean.names.contains(name)));
        if beans.iter().any(|(_, bean)| is_primary(bean)) {
            beans.retain(|(_, bean)| is_primary(bean));
        } else if beans.len() > 1 {
            beans.retain(|(_, bean)| bean.names.iter().any(|n| n == name));
        }
        beans.pop().filter(|_| beans.is_empty())
    }
}

impl<'a> Finder<'a, '_> {
    /// The text that the method `hash` returns at its end.
    fn returned(&self, file: &'a TypedFileRecord, hash: &str) -> Option<String> {
        let function = self.evaluate.function(file, hash)?;
        let mut statements = function.ast.statements.iter().rev();
        let Stmt::Return(value) = statements.find(|s| matches!(s, Stmt::Return(_)))? else {
            return None;
        };
        let names = self.evaluate.names_at(file, &function, None, &Env::new());
        text_of(&self.evaluate.value(file, value, &names))
    }
}
