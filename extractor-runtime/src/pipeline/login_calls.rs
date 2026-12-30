//! Requests to the login service that only the configuration shows. Language-neutral; the language
//! adapter finds them; here their urls get values.

use std::collections::HashMap;
use std::path::PathBuf;

use env_scraper::ScopedEnv;
use models::RestCall;
use models::interaction_kind::host_of;
use models::placeholders::{OPEN, Properties, PropertyScopes, expand_known, without_secrets};

/// Every such request of the project files `paths` with a known host. The `constants` that `env`
/// does not have are the user's, and win.
pub fn collect(
    paths: &[PathBuf],
    scopes: &PropertyScopes,
    (env, constants): (&ScopedEnv, &HashMap<String, String>),
) -> Vec<RestCall> {
    let mut calls = java_extractor::extraction::properties::login_calls(paths);
    let user = constants.iter().filter(|(name, _)| !env.contains(name));
    let user: Properties = user.map(|(k, v)| (k.clone(), v.clone())).collect();
    calls.retain_mut(|call| {
        let file = call.file_path.as_str();
        let own = scopes.scope(file).cloned().unwrap_or_default();
        let examples = env.stand_ins(file);
        // An example of a value counts only where the settings have no default.
        for with_examples in [false, true] {
            let mut read = env.lookups(file);
            read.retain(|name, _| with_examples || !examples.contains(name.as_str()));
            // One with an unknown value refers to itself, so that no default counts.
            let open = |name: &str| format!("{OPEN}{name}}}");
            let read = read
                .into_iter()
                .map(|(k, v)| (k.clone(), v.unwrap_or_else(|| open(&k))));
            let values = read.chain(own.clone()).chain(user.clone()).collect();
            call.target_uri = expand_known(&call.target_uri, Some(&values));
        }
        call.target_uri = without_secrets(&call.target_uri);
        let host = host_of(&call.target_uri);
        call.target_uri.starts_with("http") && !host.is_empty() && !host.contains(OPEN)
    });
    calls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_of_the_url() {
        let dir = tempfile::tempdir().expect("tempdir");
        let settings = "a.own=http://own\na.mine=http://own\na.file=classpath:k.pem\n";
        for (path, text) in [
            ("a/pom.xml", "<project><artifactId>a</artifactId></project>"),
            ("a/.env", "SET=http://set:80/k\nNAME=set\n"),
            (
                "a/.env.example",
                "EXAMPLE=http://example/k\nNESTED=http://${NAME}/k\n",
            ),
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
        let constants =
            ["USER", "a.mine"].map(|name| (name.to_string(), "http://user/k".to_string()));
        let constants = HashMap::from(constants);
        for (url, want) in [
            ("http://direct/k", Some("http://direct/k")),
            ("${SET}", Some("http://set:80/k")),
            ("${SET:http://default/k}", Some("http://set:80/k")),
            ("${EXAMPLE:http://default/k}", Some("http://default/k")),
            ("${EXAMPLE}", Some("http://example/k")),
            ("${USER}", Some("http://user/k")),
            ("${a.own}/k", Some("http://own/k")),
            ("${a.mine}", Some("http://user/k")),
            ("${NESTED}", Some("http://set/k")),
            ("http://me:S3@direct/k", Some("http://direct/k")),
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
