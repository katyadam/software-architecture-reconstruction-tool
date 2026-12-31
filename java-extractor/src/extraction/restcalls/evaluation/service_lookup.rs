//! Service lookups by id (`loadBalancer.choose("SHOP")`) as the host text they stand for:
//! the instance is its service id, `getHost()` the same, `getUri()` `"http://" + id`.
//! Constants as their text: only the file that writes a name knows which one it means.

use std::collections::HashSet;

use models::{
    Callable, Namespace,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{
    expr::{CONCAT_CALL, concat_call},
    java::{matcher::simple_name, parser::parse_expression},
    strings::{is_number, split_concat},
};

use super::base_urls::client_value;
use crate::extraction::{
    calls::{http_methods::named_in, type_inference::find_invoked_type},
    constants,
    restcalls::identification::client_types::has_library_type,
    type_imports::{TypeIndex, resolve},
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
pub(crate) const UNKNOWN: &str = "$value";

/// Rewrites the lookups and constants of one method.
pub(in crate::extraction) struct ServiceLookups<'a> {
    pub file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
    index: &'a TypeIndex<'a>,
    pub method: &'a Callable,
    /// Local variables that hold a lookup result.
    instances: HashSet<String>,
    /// Local variables that hold the `URI` of one.
    uris: HashSet<String>,
    /// Local variables of type `URI` or `URL`.
    addresses: HashSet<String>,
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
            addresses: HashSet::new(),
        }
    }

    pub fn rewrite_statements(&mut self, statements: &mut [Stmt]) {
        for statement in statements {
            // The rest of a URL is known, but not its parts: `uri.getPath()`.
            if let Stmt::Declaration { name, dtype, .. } = statement
                && matches!(dtype.as_deref().map(simple_name), Some("URI" | "URL"))
            {
                self.addresses.insert(name.clone());
            }
            if let Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value } =
                statement
                && *value != Expr::Empty
                && self.addresses.contains(name)
            {
                self.uris.insert(name.clone());
            }
            match statement {
                Stmt::Declaration { name, value, .. }
                | Stmt::Assignment { name, value }
                | Stmt::Replay { name, value } => {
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
                Stmt::Site { .. } | Stmt::Unread(_) | Stmt::Leave | Stmt::Raise | Stmt::Empty => {}
            }
        }
    }

    /// Keeps the known part of every text a helper method returns.
    pub fn keep_returned_text(&mut self, statements: &mut [Stmt]) {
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

    /// A URL template with its lookups and constants rewritten; call after `rewrite_statements`.
    pub fn rewrite_template(&self, template: &str) -> String {
        let operands: Vec<String> = split_concat(template)
            .into_iter()
            .map(|operand| {
                parse_expression(operand)
                    .map(|expr| (self.rewrite(&expr), expr))
                    .filter(|(rewritten, expr)| rewritten != expr && has_source(rewritten))
                    .map_or(operand.to_string(), |(rewritten, _)| source(&rewritten))
            })
            .collect();
        operands.join(" + ")
    }

    fn rewrite(&self, expr: &Expr) -> Expr {
        if let Some(id) = self.instance(expr) {
            return id;
        }
        let library_type = |start: &Expr| {
            let is_library = |t: &String| resolve(t, self.file, self.index).is_none();
            self.type_of(start).filter(is_library)
        };
        if let Some(value) = client_value(expr, &library_type) {
            return self.rewrite(&value);
        }
        match expr {
            Expr::Var(_) | Expr::Attr { .. } => self
                .constant(expr)
                .filter(|text| named_in(text).is_none())
                .map_or_else(|| expr.clone(), Expr::Literal),
            Expr::Concat(left, right) => {
                match (self.rewrite(left), self.rewrite(right)) {
                    // An addition, not a concatenation.
                    (Expr::Literal(l), Expr::Literal(r)) if is_number(&l) && is_number(&r) => {
                        Expr::Empty
                    }
                    (left, right) => Expr::Concat(Box::new(left), Box::new(right)),
                }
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
                    receiver: receiver.as_deref().map(|r| match r {
                        // `Urls.BASE.concat(..)` is another text than the constant.
                        Expr::Var(_) | Expr::Attr { .. } => Box::new(r.clone()),
                        _ => Box::new(self.rewrite(r)),
                    }),
                    args: args.iter().map(|arg| self.rewrite(arg)).collect(),
                }
            }
            Expr::Joined { vals } => Expr::Joined {
                vals: vals.iter().map(|side| self.rewrite(side)).collect(),
            },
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
                    .map(|id| concat_call(vec![self.spelled_out(id)]))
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
            Expr::Concat(left, right) => {
                concat_call(vec![self.returned(left), self.returned(right)])
            }
            Expr::Var(_) => self.spelled_out(expr),
            other => other.clone(),
        }
    }

    /// The declared type of a variable or field.
    fn type_of(&self, variable: &Expr) -> Option<String> {
        let Expr::Var(name) = variable else {
            return None;
        };
        let own = name.strip_prefix("this.");
        let parameter = self.method.parameters.iter().find(|p| p.name == *name);
        match parameter {
            Some(parameter) => parameter.datatype.clone(),
            None => find_invoked_type(
                own.unwrap_or(name),
                &own.is_none().then(|| self.method.name.clone()),
                &Some(self.class().to_string()),
                &self.file.assignments,
            ),
        }
    }

    fn is_lookup_client(&self, receiver: &Expr) -> bool {
        self.type_of(receiver).is_some_and(|written| {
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
        let text = self.text_of(name).filter(|text| named_in(text).is_none());
        text.map_or_else(|| id.clone(), Expr::Literal)
    }

    /// Text of the constant or field that `expr` (`BASE`, `this.base`, `Urls.BASE`) names.
    pub fn constant(&self, expr: &Expr) -> Option<String> {
        let name = match expr {
            Expr::Var(name) => name.clone(),
            Expr::Attr { object, field } => match object.as_ref() {
                Expr::Var(object) => format!("{object}.{field}"),
                _ => return None,
            },
            _ => return None,
        };
        // Most owners are library types; the index tells without a look at every file.
        let declared = match name.rsplit_once('.') {
            None | Some(("this", _)) => true,
            Some((owner, _)) => resolve(owner, self.file, self.index).is_some(),
        };
        declared.then(|| self.text_of(&name)).flatten()
    }

    /// Text of the field `name` as this method sees it, unless a local variable hides it.
    fn text_of(&self, name: &str) -> Option<String> {
        let types = &self.file.declared_types;
        let bound = types.bound.get(&self.method.hash);
        if bound.is_some_and(|names| names.contains(name)) {
            return None;
        }
        let own = name.strip_prefix("this.");
        // `this` in an anonymous class is no object of the class around it.
        let hash = &self.method.hash;
        if own.is_some() && types.anonymous.contains_key(hash) {
            return None;
        }
        let nested = format!(".{}", self.class());
        let paths = types.constants.keys();
        // Types of one name must agree: the method can be in either.
        let mut texts = paths
            .filter(|path| path.as_str() == self.class() || path.ends_with(&nested))
            .map(|path| {
                // Not the field of an outer class.
                let own = own.map(|field| format!("{path}.{field}"));
                let name = own.as_deref().unwrap_or(name);
                constants::text(name, path, hash, self.file, self.files, self.index)
            });
        let text = texts.next()?;
        texts.all(|other| other == text).then_some(text)?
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
        "getUri" => concat_call(vec![Expr::Literal("http://".to_string()), id]),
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

/// A call that is still one is better known by its own text.
pub(crate) fn has_source(expr: &Expr) -> bool {
    match expr {
        Expr::Call { name, .. } => name == CONCAT_CALL,
        other => *other != Expr::Empty,
    }
}

/// Java text of a rewritten operand.
pub(crate) fn source(expr: &Expr) -> String {
    match expr {
        Expr::Literal(text) => format!("\"{text}\""),
        Expr::Var(name) => name.clone(),
        Expr::Attr { object, field } => format!("{}.{field}", source(object)),
        Expr::Concat(left, right) => format!("{} + {}", source(left), source(right)),
        Expr::Call { name, args, .. } if name == CONCAT_CALL => {
            args.iter().map(source).collect::<Vec<_>>().join(" + ")
        }
        Expr::Joined { vals } => {
            let sides = vals.iter().map(source).rev();
            let text = sides.reduce(|rest, side| format!("(true ? {side} : {rest})"));
            text.unwrap_or(UNKNOWN.to_string())
        }
        _ => UNKNOWN.to_string(),
    }
}
