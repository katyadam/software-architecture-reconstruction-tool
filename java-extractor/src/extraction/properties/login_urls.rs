//! Requests that a library sends because a setting has a url of the login service: for its keys,
//! the data of a user, or a token. No code shows them.

use std::path::PathBuf;

use models::{Argument, HttpMethod, RestCall};

use super::{BUILD_FILES, ModuleProperties, file_name, module_properties, normalized, read_file};

const DISCOVERY: &str = "/.well-known/openid-configuration";
const KEYS: &str = "spring.security.oauth2.resourceserver.jwt.jwkseturi";
const ISSUER: &str = "spring.security.oauth2.resourceserver.jwt.issueruri";
/// Settings of a login service with a name of its own, which `*` stands for.
const PROVIDER: &str = "spring.security.oauth2.client.provider.";
/// Start of the settings of Quarkus for the deployed profile. Those of others do not count.
const DEPLOYED: &str = "%prod.";
/// Part of the names of all libraries that read the settings of Spring.
const LIBRARY: &str = "oauth2";

/// Settings as `plain` writes them, by the request to their url and what the library adds to it.
/// Left out: urls for the browser of a user, and names that are only compared.
const REQUESTS: &[(HttpMethod, &str, &[&str])] = &[
    (
        HttpMethod::GET,
        "",
        &[
            KEYS,
            "spring.security.oauth2.client.provider.*.jwkseturi",
            "spring.security.oauth2.client.provider.*.userinfouri",
            // Spring Boot 1 and `spring-security-oauth2-autoconfigure`, as are those below.
            "security.oauth2.resource.jwk.keyseturi",
            "security.oauth2.resource.jwt.keyuri",
            "security.oauth2.resource.userinfouri",
            // MicroProfile JWT; can also be a file.
            "mp.jwt.verify.publickey.location",
        ],
    ),
    (
        HttpMethod::GET,
        DISCOVERY,
        &[ISSUER, "spring.security.oauth2.client.provider.*.issueruri"],
    ),
    (
        HttpMethod::POST,
        "",
        &[
            "spring.security.oauth2.resourceserver.opaquetoken.introspectionuri",
            "spring.security.oauth2.client.provider.*.tokenuri",
            "security.oauth2.resource.tokeninfouri",
            "security.oauth2.client.accesstokenuri",
        ],
    ),
];

/// The requests of the modules of `paths`, read from disk, with placeholders in the urls.
pub fn login_calls(paths: &[PathBuf]) -> Vec<RestCall> {
    calls_with(&normalized(paths), |p| std::fs::read_to_string(p).ok())
}

fn calls_with(paths: &[String], read: impl Fn(&str) -> Option<String>) -> Vec<RestCall> {
    let modules = module_properties(paths, &read);
    let mut out = Vec::new();
    for m in &modules {
        let keys = m.properties.keys();
        let known: Vec<&str> = keys.filter_map(|k| Some(request(k)?.2)).collect();
        if known.is_empty() {
            continue;
        }
        for (file, holder) in settings_files(m, &modules, &read) {
            for (key, url) in read_file(file, &read).unwrap_or_default() {
                let Some((method, added, name)) = request(&key) else {
                    continue;
                };
                if name == ISSUER && known.contains(&KEYS) {
                    continue;
                }
                let url = format!("{}{added}", url.trim().trim_end_matches('/'));
                let call = call(&holder, (&key, file), method, url);
                // A Maven and a Gradle build can share a root.
                if !out.contains(&call) {
                    out.push(call);
                }
            }
        }
    }
    out
}

fn call(holder: &str, (key, file): (&str, &str), method: HttpMethod, url: String) -> RestCall {
    RestCall {
        file_path: holder.to_string(),
        http_method: method,
        target_uri: url,
        // The evidence: a setting has no function.
        call_arguments: vec![Argument {
            assigned_variable: key.to_string(),
            value: file.to_string(),
            datatype: None,
        }],
        ..Default::default()
    }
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
    m.files
        .iter()
        .map(|f| (f, f.clone()))
        .chain(shared)
        .collect()
}

/// Where a module at `root` can have its build files.
fn build_files(root: &str) -> impl Iterator<Item = String> + '_ {
    BUILD_FILES.iter().map(move |name| format!("{root}/{name}"))
}

/// The method, the addition to the url and the plain name of a setting that causes a request.
fn request(key: &str) -> Option<(HttpMethod, &'static str, &'static str)> {
    let key = plain(key);
    REQUESTS.iter().find_map(|(method, added, names)| {
        let name = names.iter().find(|name| **name == key)?;
        Some((*method, *added, *name))
    })
}

/// `key` in the one form for all spellings that Spring takes: `jwk-set-uri`, `jwkSetUri`.
fn plain(key: &str) -> String {
    let key = key.strip_prefix(DEPLOYED).unwrap_or(key);
    let key = key.replace(['-', '_'], "").to_lowercase();
    let of_provider = key.strip_prefix(PROVIDER).and_then(|k| k.rsplit_once('.'));
    match of_provider {
        Some((_, setting)) => format!("{PROVIDER}*.{setting}"),
        None => key,
    }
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
                "spring.security.oauth2.client.provider.my.own.token-uri=http://t".into(),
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
