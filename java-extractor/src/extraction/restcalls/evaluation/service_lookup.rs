//! Service lookups by id (`loadBalancer.choose("SHOP")`) as the host text they stand for:
//! the instance is its service id, `getHost()` the same, `getUri()` `"http://" + id`.

use std::collections::HashSet;

use models::{
    Callable, Namespace,
    ir::{
        ast::{Expr, Stmt},
        language_rules::ConstantName,
        project::TypedFileRecord,
    },
};
use statix::{
    expr::CONCAT_CALL,
    java::parser::parse_expression,
    strings::{split_concat, unquote},
};

use crate::extraction::{
    calls::type_inference::find_invoked_type, constants::declaration,
    endpoints::annotations::strip_comments,
    restcalls::identification::client_types::has_library_type, type_imports::TypeIndex,
};

/// Methods that pass on the instances found, or one of them.
const SELECTORS: &[&str] = &[
    "get",
    "getFirst",
    "stream",
    "findFirst",
    "findAny",
    "orElse",
    "orElseThrow",
    "iterator",
    "next",
];

/// Source name for a value nothing is known about; no Java name starts like this by convention.
const UNKNOWN: &str = "$value";

/// Rewrites the lookups of one method.
pub(super) struct ServiceLookups<'a> {
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
    index: &'a TypeIndex<'a>,
    method: &'a Callable,
    /// Local variables that hold a lookup result.
    instances: HashSet<String>,
    /// Local variables that hold the `URI` of one.
    uris: HashSet<String>,
}

impl<'a> ServiceLookups<'a> {
    pub fn new(
        file: &'a TypedFileRecord,
        files: &'a [TypedFileRecord],
        index: &'a TypeIndex<'a>,
        method: &'a Callable,
    ) -> Self {
        Self {
            file,
            files,
            index,
            method,
            instances: HashSet::new(),
            uris: HashSet::new(),
        }
    }

    pub fn rewrite_statements(&mut self, statements: &mut [Stmt]) {
        for statement in statements {
            match statement {
                Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value } => {
                    if self.instance(value).is_some() {
                        self.instances.insert(name.clone());
                    } else if self.uri(value).is_some() {
                        self.uris.insert(name.clone());
                    }
                    *value = self.rewrite(value);
                }
                Stmt::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    *condition = self.rewrite(condition);
                    self.rewrite_statements(then_branch);
                    self.rewrite_statements(else_branch.as_deref_mut().unwrap_or_default());
                }
                Stmt::TryCatch {
                    try_branch,
                    catch_branch,
                } => {
                    self.rewrite_statements(try_branch);
                    self.rewrite_statements(catch_branch);
                }
                Stmt::Return(value) => *value = self.rewrite(value),
                Stmt::Empty => {}
            }
        }
    }

    /// Keeps the known part of every text a helper method returns.
    pub fn keep_returned_text(&self, statements: &mut [Stmt]) {
        for statement in statements {
            match statement {
                Stmt::Return(value) => *value = self.returned(value),
                Stmt::If {
                    then_branch,
                    else_branch,
                    ..
                } => {
                    self.keep_returned_text(then_branch);
                    self.keep_returned_text(else_branch.as_deref_mut().unwrap_or_default());
                }
                Stmt::TryCatch {
                    try_branch,
                    catch_branch,
                } => {
                    self.keep_returned_text(try_branch);
                    self.keep_returned_text(catch_branch);
                }
                _ => {}
            }
        }
    }

    /// A URL template with its lookups rewritten; call after `rewrite_statements`.
    pub fn rewrite_template(&self, template: &str) -> String {
        let template = strip_comments(template);
        let operands: Vec<String> = split_concat(&template)
            .into_iter()
            .map(|operand| {
                parse_expression(operand)
                    .map(|expr| (self.rewrite(&expr), expr))
                    .filter(|(rewritten, expr)| rewritten != expr && *rewritten != Expr::Empty)
                    .map_or(operand.to_string(), |(rewritten, _)| source(&rewritten))
            })
            .collect();
        operands.join(" + ")
    }

    fn rewrite(&self, expr: &Expr) -> Expr {
        if let Some(id) = self.instance(expr) {
            return id;
        }
        match expr {
            Expr::Concat(left, right) => {
                Expr::Concat(Box::new(self.rewrite(left)), Box::new(self.rewrite(right)))
            }
            Expr::Call {
                name,
                receiver,
                args,
            } => {
                if let Some(id) = receiver.as_deref().and_then(|r| self.instance(r)) {
                    return property(name, id);
                }
                if let Some(uri) = receiver.as_deref().and_then(|r| self.uri(r)) {
                    return uri_property(name, uri);
                }
                Expr::Call {
                    name: name.clone(),
                    receiver: receiver.as_deref().map(|r| Box::new(self.rewrite(r))),
                    args: args.iter().map(|arg| self.rewrite(arg)).collect(),
                }
            }
            other => other.clone(),
        }
    }

    /// Service id behind `expr`, if it is a lookup, its result or an instance taken from it.
    fn instance(&self, expr: &Expr) -> Option<Expr> {
        match expr {
            Expr::Var(name) => self.instances.contains(name).then(|| expr.clone()),
            Expr::Call {
                name,
                receiver: Some(receiver),
                args,
            } => {
                if SELECTORS.contains(&name.as_str())
                    && let Some(id) = self.instance(receiver)
                {
                    return Some(id);
                }
                let lookup = matches!(name.as_str(), "choose" | "getInstances");
                (lookup && self.is_lookup_client(receiver))
                    .then(|| args.first())
                    .flatten()
                    .map(|id| concat(vec![self.spelled_out(id)]))
            }
            _ => None,
        }
    }

    /// Text of the `URI` of an instance.
    fn uri(&self, expr: &Expr) -> Option<Expr> {
        match expr {
            Expr::Var(name) => self.uris.contains(name).then(|| expr.clone()),
            Expr::Call { name, receiver, .. } if name == "getUri" => {
                let id = self.instance(receiver.as_deref()?)?;
                Some(property(name, id))
            }
            _ => None,
        }
    }

    /// A returned text: constants spelled out, unknown operands kept.
    fn returned(&self, expr: &Expr) -> Expr {
        match expr {
            Expr::Concat(left, right) => concat(vec![self.returned(left), self.returned(right)]),
            Expr::Var(_) => self.spelled_out(expr),
            other => other.clone(),
        }
    }

    fn is_lookup_client(&self, receiver: &Expr) -> bool {
        let Expr::Var(name) = receiver else {
            return false;
        };
        let own = name.strip_prefix("this.");
        let parameter = self.method.parameters.iter().find(|p| p.name == *name);
        let written = match parameter {
            Some(parameter) => parameter.datatype.clone(),
            None => find_invoked_type(
                own.unwrap_or(name),
                &own.is_none().then(|| self.method.name.clone()),
                &Some(self.class().to_string()),
                &self.file.assignments,
            ),
        };
        written.is_some_and(|written| {
            has_library_type(&written, self.file, self.index, |library| {
                library.ends_with("LoadBalancerClient") || library.ends_with("DiscoveryClient")
            })
        })
    }

    /// `id`, or its literal if it is a constant: a method called elsewhere does not see this file's.
    fn spelled_out(&self, id: &Expr) -> Expr {
        let Expr::Var(name) = id else {
            return self.rewrite(id);
        };
        let nested = format!(".{}", self.class());
        let mut types = self.file.declared_types.constants.keys();
        let class = types.find(|path| path.as_str() == self.class() || path.ends_with(&nested));
        match declaration(name, class.map(String::as_str), self.file, self.files) {
            ConstantName::Declared { value, .. }
                if !self.method.parameters.iter().any(|p| p.name == *name) =>
            {
                unquote(value.trim()).map_or(id.clone(), |text| Expr::Literal(text.to_string()))
            }
            _ => id.clone(),
        }
    }

    fn class(&self) -> &str {
        match &self.method.namespace {
            Namespace::Class(name) | Namespace::Module(name) => name,
        }
    }
}

/// `instance.<name>()` of the instance of service `id`; the port and the rest are unknown.
fn property(name: &str, id: Expr) -> Expr {
    match name {
        "getHost" | "getServiceId" => id,
        "getUri" => concat(vec![Expr::Literal("http://".to_string()), id]),
        _ => Expr::Empty,
    }
}

/// `uri.<name>()` of an instance's URI, given as text.
fn uri_property(name: &str, uri: Expr) -> Expr {
    match (name, uri) {
        ("toString", uri) => uri,
        ("getHost" | "getAuthority", Expr::Call { mut args, .. }) => args.pop().unwrap_or_default(),
        _ => Expr::Empty,
    }
}

fn concat(args: Vec<Expr>) -> Expr {
    Expr::Call {
        name: CONCAT_CALL.to_string(),
        receiver: None,
        args,
    }
}

/// Java text of a rewritten operand.
fn source(expr: &Expr) -> String {
    match expr {
        Expr::Literal(text) => format!("\"{text}\""),
        Expr::Var(name) => name.clone(),
        Expr::Concat(left, right) => format!("{} + {}", source(left), source(right)),
        Expr::Call { name, args, .. } if name == CONCAT_CALL => {
            args.iter().map(source).collect::<Vec<_>>().join(" + ")
        }
        _ => UNKNOWN.to_string(),
    }
}
