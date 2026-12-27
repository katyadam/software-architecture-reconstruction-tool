//! Routers that a package declares in struct fields and variables. Its files get them like
//! constants, each with a value that makes such a router.

use std::collections::BTreeMap;

use models::{Assignment, Import, Scope, ir::project::TypedFileRecord};

use super::{
    endpoint_frameworks::{
        ROUTER_CONSTRUCTORS, ROUTER_PARAMETER_TYPES, SERVE_MUX_PARAMETER_TYPES, is_router_type,
    },
    package_constants::{Source, unknown_value},
    shared::PACKAGE_MEMBER,
    struct_types::PACKAGE_VARIABLES,
};

/// Types that may have a prefix, which is not known for a field.
const GROUPS: &[&str] = &["Group", ".IRouter", ".IRoutes", "fiber.Router"];
const NEW_SERVE_MUX: &str = "http.NewServeMux()";

/// Key of the declared type of a variable, or of a field in whatever struct, `s.router`.
pub(super) fn router_key(name: &str) -> String {
    let field = name.rfind('.').unwrap_or(0);
    format!("{PACKAGE_MEMBER}{}", &name[field..])
}

/// The fields and variables of each source with the type of a router, by [`router_key`], but no
/// field that has another type in another struct of the package.
pub(super) fn typed(
    files: &[TypedFileRecord],
    sources: &[Source],
) -> Vec<BTreeMap<String, Assignment>> {
    let names = |source: &Source| {
        let file = &files[source.index];
        let types = file.declared_types.constants.iter();
        types.flat_map(move |(holder, names)| {
            let dot = if holder == PACKAGE_VARIABLES { "" } else { "." };
            let key = move |name| router_key(&format!("{dot}{name}"));
            names
                .iter()
                .map(move |(name, text)| (key(name), new_router(text, &file.imports)))
        })
    };
    let of_source = |source: &Source| {
        let package = |s: &&Source| s.dir == source.dir && s.package == source.package;
        let is_clear = |(key, value): &(String, &str)| {
            let mut same = sources.iter().filter(package).flat_map(names);
            same.all(|(other, text)| other != *key || text == Some(*value))
        };
        let routers = names(source).filter_map(|(key, value)| Some((key, value?)));
        routers
            .filter(is_clear)
            .map(|(key, value)| (key, unknown_value(&Scope::Global, value).1))
            .collect()
    };
    sources.iter().map(of_source).collect()
}

/// Whether the package variable `declared` is a router; `text`: its type or value as written.
pub(super) fn is_router(declared: &Assignment, text: &str, imports: &[Import]) -> bool {
    makes_router(&declared.value)
        || is_router_type(text, imports, ROUTER_PARAMETER_TYPES)
        || is_router_type(text, imports, SERVE_MUX_PARAMETER_TYPES)
}

/// Whether `value` is a new router or a group: `r.Group("/shop")`.
pub(super) fn makes_router(value: &str) -> bool {
    let mut new = ROUTER_CONSTRUCTORS.iter().chain([&NEW_SERVE_MUX]);
    value.contains(".Group(\"") || new.any(|new| value.starts_with(new))
}

/// A value that makes a router of this type: `*gin.Engine`.
fn new_router(datatype: &str, imports: &[Import]) -> Option<&'static str> {
    if is_router_type(datatype, imports, SERVE_MUX_PARAMETER_TYPES) {
        return Some(NEW_SERVE_MUX);
    }
    let is_group = GROUPS.iter().any(|group| datatype.ends_with(group));
    let is_router = !is_group && is_router_type(datatype, imports, ROUTER_PARAMETER_TYPES);
    is_router.then_some("chi.NewRouter()")
}
