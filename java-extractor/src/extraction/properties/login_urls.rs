//! Requests that a library sends because a setting has a url of the login service: for its keys,
//! the data of a user, or a token. No code shows them.

use std::collections::BTreeSet;
use std::path::PathBuf;

use models::{Argument, HttpMethod, RestCall};

use super::shared::APP_NAME;
use super::{BUILD_FILES, ModuleProperties, file_name, module_properties, normalized, read_file};

const KEYS: &str = "spring.security.oauth2.resourceserver.jwt.jwkseturi";
const ISSUER: &str = "spring.security.oauth2.resourceserver.jwt.issueruri";
const DISCOVERY: &str = "/.well-known/openid-configuration";
/// Settings, as `plain` writes them, to whose url a library sends a request. Of each group it uses
/// only the first that is set. The urls that the browser of a user opens are left out.
const REQUESTS: &[&[&str]] = &[
    &[KEYS, ISSUER],
    &[
        "security.oauth2.resource.jwk.keyseturi",
        "security.oauth2.resource.jwt.keyuri",
        "security.oauth2.resource.tokeninfouri",
        "security.oauth2.resource.userinfouri",
    ],
    &["security.oauth2.client.accesstokenuri"],
    &["spring.security.oauth2.resourceserver.opaquetoken.introspectionuri"],
    // Can also be a file.
    &["mp.jwt.verify.publickey.location"],
];
/// Ends of those whose url gets a `POST`, with a token or credentials.
const SENT_TO: &[&str] = &[".tokeninfouri", ".accesstokenuri", ".introspectionuri"];
/// Part of the names of all libraries that read the settings of Spring.
const LIBRARY: &str = "oauth2";

/// The requests of the modules of `paths`, read from disk, with placeholders in the urls.
pub fn login_calls(paths: &[PathBuf]) -> Vec<RestCall> {
    calls_with(&normalized(paths), |p| std::fs::read_to_string(p).ok())
}

fn calls_with(paths: &[String], read: impl Fn(&str) -> Option<String>) -> Vec<RestCall> {
    let modules = module_properties(paths, &read);
    let (mut out, mut seen) = (Vec::new(), BTreeSet::new());
    for m in &modules {
        if !m.properties.keys().any(|key| group(&plain(key)).is_some()) {
            continue;
        }
        let files = settings_files(m, &modules, &read).into_iter();
        let files = files.filter_map(|(f, holder)| Some((f, holder, read_file(f, &read)?)));
        let files: Vec<_> = files.collect();
        for (file, holder, settings) in &files {
            // General and shared files hold for each profile.
            let is_shared = |f: &String| is_general(f) || m.shared.contains(f);
            let together = files.iter().filter(|(f, ..)| f == file || is_shared(f));
            let set: Vec<String> = together
                .flat_map(|(.., p)| p.keys().map(|k| plain(k)))
                .collect();
            for (key, url) in settings {
                let setting = plain(key);
                let group = group(&setting).unwrap_or_default();
                let used = group.iter().find(|s| set.iter().any(|k| k == *s));
                // A Maven and a Gradle build can share a root.
                if used == Some(&&*setting) && seen.insert([holder, file, key].map(String::from)) {
                    out.push(call(holder, (key, file), url));
                }
            }
        }
    }
    out
}

fn group(setting: &str) -> Option<&'static [&'static str]> {
    REQUESTS.iter().copied().find(|g| g.contains(&setting))
}

fn is_general(file: &str) -> bool {
    let name = file_name(file).split('.').next();
    matches!(name, Some("application" | "bootstrap"))
}

fn call(holder: &str, (key, file): (&str, &str), url: &str) -> RestCall {
    let setting = plain(key);
    let added = if setting == ISSUER { DISCOVERY } else { "" };
    let is_post = SENT_TO.iter().any(|end| setting.ends_with(end));
    RestCall {
        file_path: holder.to_string(),
        http_method: if is_post {
            HttpMethod::POST
        } else {
            HttpMethod::GET
        },
        target_uri: format!("{}{added}", url.trim().trim_end_matches('/')),
        // The evidence: a setting has no function.
        call_arguments: vec![Argument {
            assigned_variable: key.to_string(),
            value: file.to_string(),
            datatype: None,
        }],
        ..Default::default()
    }
}

/// The files with settings of `m`, each with the path that stands for the module: what a config
/// server has lies in another one. Its file for all services counts only with the library.
fn settings_files<'a>(
    m: &'a ModuleProperties,
    modules: &[ModuleProperties],
    read: &impl Fn(&str) -> Option<String>,
) -> Vec<(&'a String, String)> {
    let has_library = |i: &usize| {
        let mut files = BUILD_FILES.iter();
        files.any(|f| {
            read(&format!("{}/{f}", modules[*i].root)).is_some_and(|t| t.contains(LIBRARY))
        })
    };
    let mut files: Vec<_> = m.files.iter().map(|f| (f, f.clone())).collect();
    let app = m.properties.get(APP_NAME).map(String::as_str);
    for file in &m.shared {
        let is_for_one = !is_general(file) || app.is_some() && file.rsplit('/').nth(1) == app;
        if is_for_one || m.uses.iter().any(has_library) {
            files.push((file, format!("{}/", m.root)));
        }
    }
    files
}

/// `key` in one form for all that Spring takes: `jwk-set-uri`, `jwkSetUri`.
fn plain(key: &str) -> String {
    key.replace(['-', '_'], "").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const POM: &str = "<project><artifactId>{}</artifactId></project>";

    /// `file url` of each call of the modules `a` and `b`.
    fn found(files: &[(&str, &str)]) -> Vec<String> {
        let mut all = HashMap::from([("p/a/pom.xml", POM), ("p/b/pom.xml", POM)]);
        all.extend(files.iter().copied());
        let mut paths: Vec<String> = all.keys().map(|p| p.to_string()).collect();
        paths.sort();
        let calls = calls_with(&paths, |p| all.get(p).map(|t| t.to_string()));
        let text = |c: RestCall| format!("{} {:?} {}", c.file_path, c.http_method, c.target_uri);
        calls.into_iter().map(text).collect()
    }

    #[test]
    fn requests_of_the_settings() {
        const FILE: &str = "p/a/src/main/resources/application.properties";
        let old = "security.oauth2.resource.";
        let jwt = "spring.security.oauth2.resourceserver.jwt.";
        for (text, want) in [
            (format!("{jwt}jwk-set-uri=${{K}}"), Some("GET ${K}")),
            (
                format!("{jwt}issuerUri=http://i/"),
                Some("GET http://i/.well-known/openid-configuration"),
            ),
            (
                format!("{jwt}issuer-uri=http://i\n{jwt}jwk-set-uri=http://k"),
                Some("GET http://k"),
            ),
            (
                format!("{old}token-info-uri=http://t\n{old}user-info-uri=http://u"),
                Some("POST http://t"),
            ),
            (
                "mp.jwt.verify.publickey.location=http://k".into(),
                Some("GET http://k"),
            ),
            (
                "security.oauth2.client.user-authorization-uri=http://b".into(),
                None,
            ),
            (format!("#{jwt}jwk-set-uri=http://k"), None),
        ] {
            let want: Vec<_> = want.into_iter().map(|w| format!("{FILE} {w}")).collect();
            assert_eq!(found(&[(FILE, &text)]), want, "{text}");
        }
    }

    #[test]
    fn issuer_counts_without_a_key_url_in_its_profile() {
        let jwt = "spring.security.oauth2.resourceserver.jwt.";
        let (issuer, keys) = (
            format!("{jwt}issuer-uri=http://i"),
            format!("{jwt}jwk-set-uri=http://k"),
        );
        let general = "p/a/src/main/resources/application.properties";
        let dev = "p/a/src/main/resources/application-dev.properties";
        assert_eq!(found(&[(general, &issuer), (dev, &keys)]).len(), 2);
        assert_eq!(found(&[(general, &keys), (dev, &issuer)]).len(), 1);
    }

    #[test]
    fn shared_file_for_all_needs_the_library() {
        let served = "p/config/src/main/resources/";
        let config = [served, "application.yml"].concat();
        let shared = [served, "shared/application.yml"].concat();
        let library =
            "<artifactId>b</artifactId><artifactId>spring-cloud-starter-oauth2</artifactId>";
        let got = found(&[
            ("p/config/pom.xml", POM),
            (
                &config,
                "spring.cloud.config.server.native.search-locations: classpath:/shared",
            ),
            (&shared, "security.oauth2.resource.userInfoUri: http://u/me"),
            ("p/b/pom.xml", library),
        ]);
        assert_eq!(got, ["p/b/ GET http://u/me"]);

        let own = "spring.application.name=b\nsecurity.oauth2.resource.user-info-uri=http://u/me";
        let got = found(&[
            ("p/config/pom.xml", POM),
            (
                &config,
                "spring.cloud.config.server.native.search-locations: [classpath:/shared]",
            ),
            (
                &[served, "shared/b.yml"].concat(),
                "security.oauth2.resource.jwk.key-set-uri: http://k",
            ),
            ("p/b/src/main/resources/application.properties", own),
        ]);
        assert_eq!(got, ["p/b/ GET http://k"]);
    }
}
