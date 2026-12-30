//! Requests that a library sends because a setting has a url of the login service: for its keys,
//! the data of a user, or a token. No code shows them.

use std::path::PathBuf;

use models::{Argument, HttpMethod, RestCall};

use super::{BUILD_FILES, ModuleProperties, file_name, module_properties, normalized, read_file};

const KEYS: &str = "spring.security.oauth2.resourceserver.jwt.jwkseturi";
const ISSUER: &str = "spring.security.oauth2.resourceserver.jwt.issueruri";
/// What Spring adds to the url of an issuer to find its keys.
const DISCOVERY: &str = "/.well-known/openid-configuration";
/// Settings, as `plain` writes them, whose url gets a `GET`. That of MicroProfile can also be a
/// file. The urls that the browser of a user opens are left out.
const READ: &[&str] = &[
    KEYS,
    ISSUER,
    "security.oauth2.resource.jwk.keyseturi",
    "security.oauth2.resource.jwt.keyuri",
    "security.oauth2.resource.userinfouri",
    "mp.jwt.verify.publickey.location",
];
/// Those whose url gets a `POST` with a token or credentials.
const SENT_TO: &[&str] = &[
    "spring.security.oauth2.resourceserver.opaquetoken.introspectionuri",
    "security.oauth2.resource.tokeninfouri",
    "security.oauth2.client.accesstokenuri",
];
/// Part of the names of all libraries that read the settings of Spring.
const LIBRARY: &str = "oauth2";

/// The requests of the modules of `paths`, read from disk, with placeholders in the urls.
pub fn login_calls(paths: &[PathBuf]) -> Vec<RestCall> {
    calls_with(&normalized(paths), |p| std::fs::read_to_string(p).ok())
}

fn calls_with(paths: &[String], read: impl Fn(&str) -> Option<String>) -> Vec<RestCall> {
    let modules = module_properties(paths, &read);
    let mut out = Vec::new();
    for m in &modules {
        let known: Vec<String> = m.properties.keys().map(|k| plain(k)).collect();
        if !known.iter().any(|key| method(key).is_some()) {
            continue;
        }
        // With a url for the keys, the issuer is only compared.
        let has_keys = known.iter().any(|key| key == KEYS);
        for (file, holder) in settings_files(m, &modules, &read) {
            let settings = read_file(file, &read).unwrap_or_default().into_iter();
            for (key, url) in settings.filter(|(key, _)| !(has_keys && plain(key) == ISSUER)) {
                // A Maven and a Gradle build can share a root.
                let call = call(&holder, (key, file), &url);
                out.extend(call.filter(|call| !out.contains(call)));
            }
        }
    }
    out
}

fn call(holder: &str, (key, file): (String, &str), url: &str) -> Option<RestCall> {
    let setting = plain(&key);
    let added = if setting == ISSUER { DISCOVERY } else { "" };
    Some(RestCall {
        file_path: holder.to_string(),
        http_method: method(&setting)?,
        target_uri: format!("{}{added}", url.trim().trim_end_matches('/')),
        // The evidence: a setting has no function.
        call_arguments: vec![Argument {
            assigned_variable: key,
            value: file.to_string(),
            datatype: None,
        }],
        ..Default::default()
    })
}

/// The files with settings of `m`, each with the file that stands for the module: what a config
/// server has lies in another one. Its file for all services says nothing about those without the
/// library.
fn settings_files<'a>(
    m: &'a ModuleProperties,
    modules: &[ModuleProperties],
    read: &impl Fn(&str) -> Option<String>,
) -> Vec<(&'a String, String)> {
    let uses_library = || {
        let used = m.uses.iter().flat_map(|i| build_files(&modules[*i].root));
        used.filter_map(|path| read(&path))
            .any(|build| build.contains(LIBRARY))
    };
    let holder = || build_files(&m.root).find(|path| read(path).is_some());
    let shared = m.shared.iter().filter(|f| {
        let is_for_all = file_name(f).starts_with("application.");
        !is_for_all || uses_library()
    });
    let shared = shared.filter_map(|f| Some((f, holder()?)));
    let own = m.files.iter().map(|f| (f, f.clone()));
    own.chain(shared).collect()
}

fn build_files(root: &str) -> impl Iterator<Item = String> + '_ {
    BUILD_FILES.iter().map(move |name| format!("{root}/{name}"))
}

fn method(setting: &str) -> Option<HttpMethod> {
    let read = READ.contains(&setting).then_some(HttpMethod::GET);
    read.or_else(|| SENT_TO.contains(&setting).then_some(HttpMethod::POST))
}

/// `key` in one form for all that Spring takes, `jwk-set-uri` and `jwkSetUri`, and without the
/// deployed profile of Quarkus. Keys of its other profiles do not count.
fn plain(key: &str) -> String {
    let key = key.strip_prefix("%prod.").unwrap_or(key);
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
                "security.oauth2.resource.token-info-uri=http://t".into(),
                Some("POST http://t"),
            ),
            (
                "%prod.mp.jwt.verify.publickey.location=http://k".into(),
                Some("GET http://k"),
            ),
            (
                "%dev.mp.jwt.verify.publickey.location=http://k".into(),
                None,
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
        assert_eq!(got, ["p/b/pom.xml GET http://u/me"]);
    }
}
