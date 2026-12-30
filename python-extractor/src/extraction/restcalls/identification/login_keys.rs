//! `PyJWKClient(url)` of PyJWT: gets the keys of the login service when the first token comes.

use models::{
    HttpMethod, RestCall,
    ir::project::{Sited, TypedFileRecord},
};

use super::{request::named, urllib};

pub fn identify(file: &TypedFileRecord) -> Vec<Sited<RestCall>> {
    let clients = file.call_statements.iter();
    let clients = clients.filter(|call| is_client(&call.metadata.function_name, file));
    let requests = clients.filter_map(|call| {
        let arguments = &call.metadata.arguments;
        let url = named(arguments, "uri").or_else(|| arguments.first())?;
        let request = urllib::request(&call.metadata, file, (HttpMethod::GET, &url.value))?;
        Some(Sited::at(call, request))
    });
    requests.collect()
}

/// `PyJWKClient`, also under another name, or `jwt.PyJWKClient`, imported from the library.
fn is_client(function: &str, file: &TypedFileRecord) -> bool {
    let dot = function.rsplit_once('.');
    let module = dot.map_or(function, |(module, _)| module);
    let is_own = |module: &str| ["jwt", "jwt.jwks_client"].contains(&module);
    let mut names = file.imports.iter().filter(|i| i.codeword == module);
    names.any(|i| is_own(&i.orig_module) && dot.map_or(&*i.orig_name, |d| d.1) == "PyJWKClient")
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
            (
                "from jwt import PyJWKClient as K\nk = K(\"http://a/k\")\nK.x(\"http://a/k\")\n",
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
