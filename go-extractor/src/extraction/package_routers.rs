//! Routers that a package declares in struct fields and variables. Its files get them like
//! constants, each with a value that makes such a router.

use models::{Import, Scope, ir::project::TypedFileRecord};

use super::{
    endpoint_frameworks::{
        ROUTER_CONSTRUCTORS, ROUTER_PARAMETER_TYPES, SERVE_MUX_PARAMETER_TYPES, is_router_type,
    },
    package_constants::{OuterNames, Source, unknown_value},
    shared::PACKAGE_MEMBER,
    struct_types::PACKAGE_VARIABLES,
};

/// Types that may have a prefix, which is not known for a field.
const GROUPS: &[&str] = &["Group", ".IRouter", ".IRoutes"];
const NEW_SERVE_MUX: &str = "http.NewServeMux()";

/// Key of a router variable, or of a router field in whatever struct, `s.router`.
pub(super) fn router_key(name: &str) -> String {
    let field = name.rfind('.').unwrap_or(0);
    format!("{PACKAGE_MEMBER}{}", &name[field..])
}

/// The router fields and variables of each source by [`router_key`], but no field that has
/// another type in another struct of the package.
pub(super) fn of_sources(files: &[TypedFileRecord], sources: &[Source]) -> Vec<OuterNames> {
    let names = |source: &Source| {
        let file = &files[source.index];
        let types = file.declared_types.constants.iter();
        types.flat_map(move |(holder, names)| {
            let dot = if holder == PACKAGE_VARIABLES { "" } else { "." };
            let named = move |(name, text): (&String, &'_ String)| {
                (
                    router_key(&format!("{dot}{name}")),
                    router(text, &file.imports),
                )
            };
            names.iter().map(named)
        })
    };
    let of_source = |source: &Source| {
        let package = |s: &&Source| s.dir == source.dir && s.package == source.package;
        let is_clear = |(key, value): &(String, String)| {
            let mut same = sources.iter().filter(package).flat_map(names);
            same.all(|(other, text)| other != *key || text.as_ref() == Some(value))
        };
        let routers = names(source).filter_map(|(key, value)| Some((key, value?)));
        let routers = routers.filter(is_clear);
        routers
            .map(|(key, value)| (key, unknown_value(&Scope::Global, &value).1))
            .collect()
    };
    sources.iter().map(of_source).collect()
}

/// Whether `value` is a new router or a group with a plain prefix: `r.Group("/shop", auth)`.
pub(super) fn makes_router(value: &str) -> bool {
    let mut new = ROUTER_CONSTRUCTORS.iter().chain([&NEW_SERVE_MUX]);
    let group = value
        .split_once(".Group(\"")
        .and_then(|(_, args)| args.split_once('"'));
    new.any(|new| value.starts_with(new) && group.is_none())
        || group.is_some_and(|(_, rest)| rest == ")" || rest.starts_with(','))
}

/// A value that makes the router with this value or type: `*gin.Engine`.
fn router(text: &str, imports: &[Import]) -> Option<String> {
    let is = |types| is_router_type(text, imports, types);
    let is_group = GROUPS.iter().any(|group| text.ends_with(group))
        || is(&[("github.com/gofiber/fiber", &["Router"])]);
    let value = match () {
        _ if makes_router(text) => text,
        _ if is(SERVE_MUX_PARAMETER_TYPES) => NEW_SERVE_MUX,
        _ if !is_group && is(ROUTER_PARAMETER_TYPES) => "chi.NewRouter()",
        _ => return None,
    };
    Some(value.to_string())
}
