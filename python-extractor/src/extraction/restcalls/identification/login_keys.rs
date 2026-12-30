//! `PyJWKClient(url)` of PyJWT: gets the keys of the login service when the first token comes.

use models::{
    HttpMethod, RestCall,
    ir::project::{Sited, TypedFileRecord},
};

use super::{request::named, urllib};

const CLIENT: &str = "PyJWKClient";
const MODULES: [&str; 2] = ["jwt", "jwt.jwks_client"];

pub fn identify(file: &TypedFileRecord) -> Vec<Sited<RestCall>> {
    let calls = file.call_statements.iter();
    calls
        .filter(|call| is_client(&call.metadata.function_name, file))
        .filter_map(|call| {
            let arguments = &call.metadata.arguments;
            let url = named(arguments, "uri").or_else(|| arguments.first())?;
            let request = (HttpMethod::GET, url.value.as_str());
            let request = urllib::request(&call.metadata, file, request)?;
            Some(Sited::at(call, request))
        })
        .collect()
}

/// Is `function` the client, by its own name or that of its module?
fn is_client(function: &str, file: &TypedFileRecord) -> bool {
    let (module, name) = function.rsplit_once('.').unwrap_or(("", function));
    let codeword = if module.is_empty() { name } else { module };
    name == CLIENT
        && file.imports.iter().any(|import| {
            import.codeword == codeword && MODULES.contains(&import.orig_module.as_str())
        })
}

#[cfg(test)]
mod tests {
    use crate::extraction::parse::{extract_syntactic, identify};

    #[test]
    fn client_of_the_library_only() {
        for (code, want) in [
            ("import jwt\nk = jwt.PyJWKClient(\"http://a/k\", True)\n", 1),
            (
                "from jwt import PyJWKClient\ndef f():\n    PyJWKClient(uri=\"http://a/k\")\n",
                1,
            ),
            ("import jwt\nk = jwt.PyJWKClient()\n", 0),
            (
                "from own import PyJWKClient\nk = PyJWKClient(\"http://a/k\")\n",
                0,
            ),
        ] {
            let mut file = extract_syntactic(code, "a.py").expect("extracts").into();
            identify(&mut file);
            let got: Vec<_> = file.raw_restcalls.iter().map(|c| &c.item).collect();
            assert_eq!(got.len(), want, "{code}");
            for call in got {
                assert_eq!(call.http_method, models::HttpMethod::GET);
                assert_eq!(call.target_uri, "http://a/k");
            }
        }
    }
}
