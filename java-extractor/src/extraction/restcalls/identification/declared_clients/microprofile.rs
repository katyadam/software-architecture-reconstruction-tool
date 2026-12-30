//! The url of a MicroProfile REST client: its settings, or else the `baseUri` of the annotation.

use models::{
    ir::syntax::{DeclaredTypes, FileRecord},
    placeholders::{OPEN, Properties, expand_known, without_secrets},
};

use crate::extraction::{
    endpoints::annotations::{annotation_args, first_string_literal, is_named, named_arg},
    type_names::in_package,
};

const ANNOTATION: &str = "@RegisterRestClient";
/// The profile that the packaged application runs with.
const PROFILE: &str = "%prod.";

/// The `configKey`, empty without one, and the source text of the `baseUri`.
pub(super) fn registered(annotations: &[String]) -> Option<(String, Option<String>)> {
    let annotation = annotations.iter().find(|a| is_named(a, ANNOTATION))?;
    let args = annotation_args(annotation);
    let attr = |key: &str| {
        let mut args = args.iter().filter_map(|a| named_arg(a));
        args.find(|(name, _)| *name == key).map(|(_, value)| value)
    };
    let key = attr("configKey").and_then(first_string_literal);
    Some((
        key.unwrap_or_default().to_string(),
        attr("baseUri").map(without_secrets),
    ))
}

/// Gives the clients in `records` the hosts of their settings. `values_of`: the settings of a
/// file, each of them for what the ones before leave open.
pub fn bind(records: &mut [FileRecord], values_of: &dyn Fn(&str) -> Vec<Properties>) {
    for record in records {
        let types = &mut record.declared_types;
        let mut interfaces = std::mem::take(&mut types.mapped_interfaces);
        let clients = interfaces.iter_mut();
        let mut clients = clients
            .filter_map(|(path, i)| Some((path, i.config_key.as_ref()?, &mut i.host)))
            .peekable();
        if clients.peek().is_some() {
            let values = values_of(&record.file_path);
            for (path, key, host) in clients {
                let mut settings = settings(path, key, types).into_iter();
                if let Some(url) = settings.find_map(|setting| value(&setting, &values)) {
                    *host = Some(url);
                }
            }
        }
        types.mapped_interfaces = interfaces;
    }
}

/// The settings with the url of the client `path`, the one that counts first.
fn settings(path: &str, key: &str, types: &DeclaredTypes) -> Vec<String> {
    let class = in_package(&types.package, &path.replace('.', "$"));
    let simple = path.rsplit('.').next().unwrap_or(path);
    let mut settings = Vec::new();
    for name in [&class, simple, key].into_iter().filter(|n| !n.is_empty()) {
        for attribute in ["uri", "url"] {
            settings.extend([
                format!("quarkus.rest-client.\"{name}\".{attribute}"),
                format!("quarkus.rest-client.{name}.{attribute}"),
                format!("{name}/mp-rest/{attribute}"),
            ]);
        }
    }
    settings
}

/// The url that `setting` has as a literal, with a hole for each variable that stays open. The
/// environment variable of that name comes first, then the value for [`PROFILE`].
fn value(setting: &str, values: &[Properties]) -> Option<String> {
    let to_variable = |c: char| match c.is_ascii_alphanumeric() {
        true => c.to_ascii_uppercase(),
        false => '_',
    };
    let variable: String = setting.chars().map(to_variable).collect();
    let unset = format!("{OPEN}{setting}}}");
    let written = format!("{OPEN}{variable}:{OPEN}{PROFILE}{setting}:{unset}}}}}");
    let expand = |text: String, values| {
        let text = if text == unset { &written } else { &text };
        expand_known(text, Some(values))
    };
    // `http\://beta`: a properties file can escape its separators.
    let url = values.iter().fold(unset.clone(), expand).replace('\\', "");
    if url.is_empty() || url == unset || url.contains(['"', '\n']) {
        return None;
    }
    let is_whole = url.contains("://") || url.starts_with(OPEN);
    let scheme = if is_whole { "" } else { "http://" };
    Some(format!("\"{scheme}{}\"", url.replace(OPEN, "{")))
}
