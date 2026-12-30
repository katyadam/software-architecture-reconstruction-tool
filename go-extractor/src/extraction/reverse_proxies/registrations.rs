//! The path pattern that a proxy is registered with.

use tree_sitter::Node;

use super::tables::is_entry;
use crate::extraction::project_types::bindings::{Binding, binding, uses};
use crate::extraction::project_types::project::{Place, Project};
use crate::extraction::shared::split_method_and_path;

/// Router methods that put a prefix before the routes made with their result or in their closure.
const PREFIXES: &[&str] = &["Group", "Path", "PathPrefix", "Route"];
/// Router methods that put another router below a path.
const MOUNTS: &[&str] = &["Handle", "Mount", "StripPrefix"];
/// Functions of `net/http` that register a handler.
const REGISTRARS: &[&str] = &["Handle", "HandleFunc"];
/// Types whose routes have no prefix, whoever passes them.
const ROOTS: &[&str] = &["Engine", "Echo", "App", "ServeMux"];
/// Most routers that a router is made from.
const MAX_ROUTERS: usize = 8;
/// Takes a path, but serves none.
const STRIP_PREFIX: &str = "StripPrefix";

impl<'a> Project<'a> {
    /// The paths of the handler made at `place`, in its function or else in the first of
    /// `callers` that registers it. `None` if it is not registered there; empty if it is, with
    /// a path that is not known.
    pub(super) fn paths(&'a self, place: Place<'a>, callers: &[Place<'a>]) -> Option<Vec<String>> {
        let frames = std::iter::once(&place).chain(callers).enumerate();
        let mut functions = frames.filter(|(_, frame)| !is_entry(frame));
        functions.find_map(|(at, frame)| self.registered(*frame, &callers[at..]))
    }

    fn registered(&'a self, handler: Place<'a>, callers: &[Place<'a>]) -> Option<Vec<String>> {
        let mut paths = Vec::new();
        let mut is_registered = false;
        let uses = uses(handler.node, &handler.file.code);
        for node in std::iter::once(handler.node).chain(uses) {
            let path = self.path_around(handler.at(node), callers);
            is_registered |= path.as_ref().is_none_or(|path| !path.is_empty());
            paths.extend(path.filter(|path| !path.is_empty() && !paths.contains(path)));
        }
        is_registered.then_some(paths)
    }

    /// Paths of the calls that get `handler`, or a closure with it, as argument, joined.
    /// `None` if a part is not known.
    fn path_around(&'a self, handler: Place<'a>, callers: &[Place<'a>]) -> Option<String> {
        let mut path = String::new();
        let mut inner = handler.node;
        while let Some(node) = inner.parent() {
            if node.kind() == "argument_list" {
                let call = handler.at(node.parent()?);
                path = self.path_of_call(call, inner, callers)? + &path;
            }
            inner = node;
        }
        Some(path)
    }

    /// Path that `call` registers its argument `handler` with: that of its router and its own.
    fn path_of_call(
        &'a self,
        call: Place<'a>,
        handler: Node,
        callers: &[Place<'a>],
    ) -> Option<String> {
        let Some(callee) = call.field("function") else {
            return Some(String::new());
        };
        let name = callee.field("field").map(Place::text);
        if name == Some(STRIP_PREFIX) {
            return Some(String::new());
        }
        let Some(router) = callee.field("operand") else {
            return Some(String::new());
        };
        let is_library = self.is_import(router);
        if is_library && !name.is_some_and(|name| REGISTRARS.contains(&name)) {
            return Some(String::new());
        }
        let mut before = call.arguments();
        before.retain(|argument| argument.node.end_byte() <= handler.start_byte());
        let may_have_path = !before.is_empty();
        let own = before
            .into_iter()
            .filter_map(|argument| self.text(argument, callers).ok())
            // `GET /orders` of a `http.ServeMux`.
            .map(|text| split_method_and_path(&text).map_or(text, |(_, path)| path))
            .find(|text| text.starts_with('/'));
        if own.is_none() {
            // Not a registration, or one with a path that is not known.
            if may_have_path {
                return None;
            }
            // `r.PathPrefix("/x").Handler(proxy)` and `r.Group(func(r chi.Router) {..})` have
            // the path of the router.
            if !matches!(name, Some("Group" | "Handler")) {
                return Some(String::new());
            }
        }
        let prefix = self.prefix(router, callers, MAX_ROUTERS)?;
        Some(prefix + &own.unwrap_or_default())
    }

    /// Prefix of all routes of `router`; `None` if it is not known. `budget`: most steps to
    /// the routers that it is made from.
    fn prefix(&'a self, router: Place<'a>, callers: &[Place<'a>], budget: usize) -> Option<String> {
        let budget = budget.checked_sub(1)?;
        let none = Some(String::new());
        if self.is_import(router) {
            return none;
        }
        match router.node.kind() {
            "identifier" => match binding(router.node, &router.file.code) {
                Binding::Local { value, .. } => {
                    let value = router.at(value?);
                    match is_mounted(value) {
                        true => None,
                        false => self.prefix(value, callers, budget),
                    }
                }
                // The call with the closure gives the prefix.
                Binding::Closure { .. } => none,
                Binding::Parameter { datatype, .. } => {
                    let datatype = router.at(datatype).text();
                    let is_root = ROOTS.iter().any(|root| datatype.ends_with(root));
                    is_root.then(String::new)
                }
                _ => None,
            },
            "call_expression" => {
                let callee = router.field("function")?;
                let operand = callee.field("operand")?;
                let name = callee.field("field")?.text();
                let own = match router.arguments().first() {
                    Some(prefix) if PREFIXES.contains(&name) => self.text(*prefix, callers).ok()?,
                    _ => String::new(),
                };
                Some(self.prefix(operand, callers, budget)? + &own)
            }
            _ => None,
        }
    }
}

/// Whether the router that is made at `value` is put below a path of another one.
fn is_mounted(value: Place) -> bool {
    let code = &value.file.code;
    uses(value.node, code).into_iter().any(|user| {
        let list = user.parent().filter(|p| p.kind() == "argument_list");
        let callee = list.and_then(|l| l.parent()?.child_by_field_name("function"));
        let name = callee.and_then(|c| c.child_by_field_name("field"));
        name.is_some_and(|name| MOUNTS.contains(&value.at(name).text()))
    })
}
