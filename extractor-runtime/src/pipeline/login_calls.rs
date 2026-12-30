//! Requests to the login service that only the configuration shows. Language-neutral; the language
//! adapter finds them; here only their urls get values, from the properties of the module and
//! from its environment.

use std::collections::HashMap;
use std::path::PathBuf;

use env_scraper::ScopedEnv;
use models::RestCall;
use models::interaction_kind::host_of;
use models::placeholders::{OPEN, Properties, PropertyScopes, expand_known};

/// Every such request of the project files `paths` with a known host: neither the name of a
/// variable nor a file tells a service. Those of the `constants` that `env` does not have are the user's, and win.
pub fn collect(
    paths: &[PathBuf],
    scopes: &PropertyScopes,
    (env, constants): (&ScopedEnv, &HashMap<String, String>),
) -> Vec<RestCall> {
    let mut calls = java_extractor::extraction::properties::login_calls(paths);
    calls.retain_mut(|call| {
        let file = call.file_path.as_str();
        let own = scopes.scope(file).cloned().unwrap_or_default();
        let (known, stand_ins) = environment(file, env, constants);
        let mut url = call.target_uri.clone();
        // An example of a value counts only where the settings have no default.
        for mut values in [known, stand_ins] {
            values.extend(own.clone());
            url = expand_known(&url, Some(&values));
        }
        call.target_uri = url;
        is_request(&call.target_uri)
    });
    calls
}

/// The variables that `file` reads, and those of them that only an example sets. One with an
/// unknown value refers to itself, so that no default counts.
fn environment(
    file: &str,
    env: &ScopedEnv,
    constants: &HashMap<String, String>,
) -> (Properties, Properties) {
    let unknown = |name: &str| format!("{OPEN}{name}}}");
    let read = env.lookups(file).into_iter();
    let read = read.map(|(name, value)| (name.clone(), value.unwrap_or_else(|| unknown(&name))));
    let examples = env.stand_ins(file);
    let (stand_ins, mut known): (Properties, Properties) =
        read.partition(|(name, _)| examples.contains(name.as_str()));
    let user = constants.iter().filter(|(name, _)| !env.contains(name));
    known.extend(user.map(|(name, value)| (name.clone(), value.clone())));
    (known, stand_ins)
}

fn is_request(url: &str) -> bool {
    let is_http = ["http://", "https://"].iter().any(|s| url.starts_with(s));
    let host = host_of(url);
    is_http && !host.is_empty() && !host.contains(OPEN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_of_the_url() {
        let dir = tempfile::tempdir().expect("tempdir");
        let settings = "a.own=http://own\na.file=classpath:k.pem\n";
        for (path, text) in [
            ("a/pom.xml", "<project><artifactId>a</artifactId></project>"),
            ("a/.env", "SET=http://set:80/k\n"),
            ("a/.env.example", "EXAMPLE=http://example/k\n"),
            ("b/.env", "OTHER=http://other/k\n"),
        ] {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(&path, text).expect("write");
        }
        let file = dir
            .path()
            .join("a/src/main/resources/application.properties");
        std::fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
        let paths = [dir.path().join("a/pom.xml"), file.clone()];
        let env = ScopedEnv::scrape(dir.path());
        let constants = HashMap::from([("USER".to_string(), "http://user/k".to_string())]);
        for (url, want) in [
            ("http://direct/k", Some("http://direct/k")),
            ("${SET}", Some("http://set:80/k")),
            ("${SET:http://default/k}", Some("http://set:80/k")),
            ("${EXAMPLE:http://default/k}", Some("http://default/k")),
            ("${EXAMPLE}", Some("http://example/k")),
            ("${USER}", Some("http://user/k")),
            ("${a.own}/k", Some("http://own/k")),
            ("${OTHER}", None),
            ("http://${NONE}/k", None),
            ("${a.file}", None),
            ("name", None),
        ] {
            let key = "mp.jwt.verify.publickey.location";
            std::fs::write(&file, format!("{settings}{key}={url}\n")).expect("write");
            let scopes = java_extractor::extraction::properties::scopes(&paths);
            let got = collect(&paths, &scopes, (&env, &constants));
            let got: Vec<_> = got.iter().map(|c| c.target_uri.as_str()).collect();
            assert_eq!(got, want.into_iter().collect::<Vec<_>>(), "{url}");
        }
    }
}
