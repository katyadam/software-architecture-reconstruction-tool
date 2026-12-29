//! Helpers called inside the URL argument: the same targets as through a local variable (#273).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use python_extractor::extraction::parse::extract_syntactic;

use crate::pipeline::{
    call_site_values::targets, java_service_lookup::targets as targets_of_files,
};

const URL: &str = "http://beta/items";

/// Targets of a call with the URL `url` and of one with a variable of that value.
fn java(url: &str, members: &str) -> [Vec<String>; 2] {
    let load = |body: &str| {
        let client = format!(
            "package p; class Client {{ RestTemplate rest; Urls urls;
            void load(int n, String id) {{ String p = \"/items\"; {body} p = \"/none\"; }} {members} }}"
        );
        let urls =
            r#"package p; class Urls { static String of(int n) { return "http://beta/items"; } }"#;
        targets_of_files(&[("svc/Client.java", &client), ("svc/Urls.java", urls)])
    };
    [
        load(&format!("rest.getForObject({url}, X.class);")),
        load(&format!(
            "String url = {url}; rest.getForObject(url, X.class);"
        )),
    ]
}

fn python(url: &str, helpers: &str) -> [Vec<String>; 2] {
    let load = |body: &str| {
        let code = format!(
            "import requests\n\n{helpers}\n\ndef load(n, item):\n    p = \"/items\"\n{body}\n    p = \"/none\"\n"
        );
        targets("svc/client.py", &code)
    };
    [
        load(&format!("    requests.get({url})")),
        load(&format!("    url = {url}\n    requests.get(url)")),
    ]
}

#[test]
fn java_helper_in_the_argument() {
    let find = r#"String find(int n) { return "http://beta/items"; }"#;
    let base = r#"static String base(int n) { return "http://beta"; }"#;
    let join = r#"String join(String path) { return "http://beta" + path; }
        String path(int n) { return "/items"; }"#;
    for (url, members) in [
        ("find(n)", find),
        ("this.find(n)", find),
        ("Client.base(n) + \"/items\"", base),
        ("(base(n) + \"/items\")", base),
        ("base(n) /* host */ + \"/items\"", base),
        ("String.format(\"%s/items\", base(n))", base),
        ("Urls.of(n)", ""),
        ("urls.of(n)", ""),
        ("join(\"/items\")", join),
        ("join(p)", join),
        ("join(path(n))", join),
    ] {
        assert_eq!(java(url, members), [[URL], [URL]], "{url}");
    }
}

#[test]
fn python_helper_in_the_argument() {
    let find = "def find(n):\n    return 'http://beta/items'";
    let base = "def base(n):\n    return 'http://beta'";
    let join =
        "def join(path):\n    return 'http://beta' + path\n\ndef path(n):\n    return '/items'";
    for (url, helpers) in [
        ("find(n)", find),
        ("find(\n  n)", find),
        ("base(n) + '/items'", base),
        ("base(n).rstrip('/') + \"/items\"", base),
        ("join('/items')", join),
        ("join(p)", join),
        ("join(path(n))", join),
        (
            "slash(\"items\")",
            "def slash(name):\n    return 'http://beta/' + name",
        ),
    ] {
        assert_eq!(python(url, helpers), [[URL], [URL]], "{url}");
    }
}

#[test]
fn all_values_of_a_helper_count() {
    let find = r#"String find(int n) { if (n > 0) { return "http://a/i"; } return "http://b/i"; }"#;
    assert_eq!(java("find(n)", find)[0], ["http://a/i", "http://b/i"]);
    let find = "def find(n):\n    if n:\n        return 'http://a/i'\n    return 'http://b/i'";
    assert_eq!(python("find(n)", find)[0], ["http://a/i", "http://b/i"]);
    let both = python("find(n) + '/j'", find);
    assert_eq!(both[0], ["http://a/i/j", "http://b/i/j"]);
    let find =
        "def find(n, id):\n    if n:\n        return 'http://a/' + id\n    return 'http://a/all'";
    assert_eq!(
        python("find(n, item)", find),
        [
            ["http://a/{item}", "http://a/all"],
            ["http://a/{item}", "http://a/all"]
        ]
    );
}

#[test]
fn unknown_calls_give_no_text() {
    let find = "String find(int n) { return System.getenv(\"X\"); }";
    for (url, expected) in [
        ("find(n) + \"/items\"", "{find(n)}/items"),
        (
            "\"http://beta/items/\" + find(n)",
            "http://beta/items/{find(n)}",
        ),
        ("config.get(\"url\")", "{config.get(\"url\")}"),
    ] {
        assert_eq!(java(url, find)[0], [expected], "{url}");
    }
    let find = "def find(n):\n    return n.url\n\ndef key(n):\n    return 'items'\n\ndef path(n):\n    return 'items/' + n";
    for (url, expected) in [
        ("find(n) + '/items'", &["{find()}/items"] as &[_]),
        ("find(n)", &["find(n)"]),
        // Lookups in a dictionary.
        ("key(n)", &["key(n)"]),
        ("key(\"a\")", &[]),
        ("path(\"a\")", &[]),
        ("other(\"a\")", &[]),
        ("\"a\"", &[]),
    ] {
        assert_eq!(python(url, find)[0], expected, "{url}");
    }
}

/// The evaluator finds methods by name: one of another type must not take the place of a hole.
#[test]
fn java_method_of_another_type_stays_out() {
    let client = r#"package p; class Client { RestTemplate rest; Settings settings;
        void uri(java.net.URI base) { rest.getForObject(base.text() + "/a", X.class); }
        void field() { rest.getForObject(settings.text() + "/b", X.class); }
        void two() { rest.getForObject(settings.name(1) + "/c", X.class); }
        void own() { rest.getForObject(name(1) + "/d", X.class); }
        void formatted(java.net.URI base) { rest.getForObject(String.format("%s%s/e", base.text(), name(1)), X.class); }
        String name(int n) { return "http://own"; } }"#;
    let settings = r#"package p; class Settings { String text() { return "http://settings"; }
        String name(int n) { return "http://settings"; } }"#;
    let got = targets_of_files(&[("svc/Client.java", client), ("svc/Settings.java", settings)]);
    let expected = [
        "{base.text()}/a",
        "http://settings/b",
        "http://settings/c",
        "http://own/d",
        "{value}http://own/e",
    ];
    assert_eq!(got, expected);
}

#[test]
fn python_function_of_another_module_stays_out() {
    let code = |import: &str, url: &str| {
        format!("import requests\n{import}\n\ndef load(n):\n    requests.get({url})\n")
    };
    let helper = "def find(n):\n    return 'http://beta/items'\n";
    let files = |client: String, others: &[&str]| {
        let mut files = vec![("svc/client.py".to_string(), client)];
        files.extend(others.iter().map(|p| (p.to_string(), helper.to_string())));
        python_targets(&files)
    };
    for (import, url, expected) in [
        ("from svc.urls import find", "find(n)", URL),
        ("from .urls import find", "find(n)", URL),
        ("from svc import urls", "urls.find(n)", URL),
        ("import svc.urls as u", "u.find(n)", URL),
        ("from library.paths import find", "find(n)", "find(n)"),
        ("import library", "library.find(n)", "library.find(n)"),
        ("from library.urls import find", "find(n)", "find(n)"),
        ("import svc.urls", "svc.urls.find(n)", URL),
        ("", "n.find(n)", "n.find(n)"),
    ] {
        let got = files(code(import, url), &["svc/urls.py"]);
        assert_eq!(got, [expected], "{import} {url}");
    }
    // The one that the import leads to, not one of the same name.
    let client = code("from svc.urls import find", "find(n)");
    assert_eq!(files(client, &["other/urls.py", "svc/urls.py"]), [URL]);
}

#[test]
fn python_stripped_name_in_an_f_string() {
    let find = "BASE = 'http://beta/'\n\n\ndef find(path):\n    return f\"http://beta/{path.lstrip('/')}\"\n\n\ndef both(path):\n    return f\"{BASE.rstrip('/')}/{path.strip().lstrip('/')}\"\n";
    for url in [
        "find(p)",
        "both(' /items')",
        "f\"http://beta/{p.lstrip('/')}\"",
        "f\"{BASE.rstrip('/')}{p}\"",
    ] {
        assert_eq!(python(url, find), [[URL], [URL]], "{url}");
    }
    // Any other method changes the text.
    let upper = "def find(path):\n    return f\"http://beta{path.upper()}\"\n";
    let [inline, local] = python("find(p)", upper);
    assert_eq!(
        (&inline, inline.contains(&URL.to_string())),
        (&local, false)
    );
}

#[test]
fn python_variable_that_hides_an_import() {
    let file = |path: &str, code: &str| (path.to_string(), code.to_string());
    let api = "class Api:\n    def __init__(self, base):\n        self.base = base\n";
    let code = "import requests\nfrom common import *\nfrom api import Api\n\ndef ping():\n    client.ping()\n\ndef load():\n    client = Api('http://beta')\n    requests.get(client.base + '/items')\n";
    let files = [
        file("svc/client.py", code),
        file("svc/common.py", "client = make()\n"),
        file("svc/api.py", api),
    ];
    assert_eq!(python_targets(&files), [URL]);
}

#[test]
fn python_object_of_a_class_with_another_name() {
    let file = |path: &str, code: &str| (path.to_string(), code.to_string());
    let class = "import requests\n\nclass Client:\n    def __init__(self, b):\n        self.b = b\n\n    def load(self):\n        requests.get(self.b + '/items')\n";
    let files = [
        file(
            "svc/main.py",
            "from kit import Api\n\nc = Api('http://beta')\n",
        ),
        file("svc/kit/__init__.py", "from .impl import Client as Api\n"),
        file("svc/kit/impl.py", class),
    ];
    assert_eq!(python_targets(&files), [URL]);
}

#[test]
fn python_name_that_a_package_changes() {
    let file = |path: &str, code: &str| (path.to_string(), code.to_string());
    for (import, url) in [
        ("from kit import find", "find()"),
        ("from kit import Api", "Api.find()"),
        ("from kit import *", "Api.find()"),
        ("from kit import Again", "Again.find()"),
    ] {
        let code = format!("import requests\n{import}\n\ndef load():\n    requests.get({url})\n");
        let files = [
            file("svc/client.py", &code),
            file(
                "svc/kit/__init__.py",
                "from .impl import url as find, Impl as Api\nfrom .sub import Again\n",
            ),
            file(
                "svc/kit/sub/__init__.py",
                "from ..impl import Impl as Again\n",
            ),
            file(
                "svc/kit/impl.py",
                "def url():\n    return 'http://beta/items'\n\n\ndef find():\n    return 'http://wrong/items'\n\n\nclass Impl:\n    @staticmethod\n    def find():\n        return 'http://beta/items'\n",
            ),
        ];
        assert_eq!(python_targets(&files), [URL], "{import}");
    }
}

fn python_targets(files: &[(String, String)]) -> Vec<String> {
    let records = files
        .iter()
        .map(|(path, code)| extract_syntactic(code, path).expect("extraction should succeed"));
    let consts = PerFileModuleConsts::default();
    let ir = build_project_ir(records.collect());
    let evaluated = evaluate(&ir, &HashMap::new(), &HashMap::new(), &consts);
    let calls = evaluated.restcalls.into_iter();
    calls.map(|call| call.target_uri).collect()
}

#[test]
fn python_static_method_of_the_own_class() {
    let code = "import requests\n\nclass C:\n    @staticmethod\n    def find(n):\n        return 'http://beta/items'\n\n    def load(self, n):\n        requests.get(self.find(n))\n        requests.get(C.find(n))\n        requests.get(n.find(n))\n";
    assert_eq!(targets("svc/client.py", code), [URL, URL, "n.find(n)"]);
}

#[test]
fn java_method_of_a_related_type() {
    let client = r#"package p; import static p.Urls.fixed; class Client extends Base { RestTemplate rest; Settings settings; Other other;
        void a(int n,
               String id) { Urls u = new Urls(); rest.getForObject(u.of(n), X.class); }
        void b() { rest.getForObject(inherited(1), X.class); }
        void c() { rest.getForObject(settings.url(), X.class); }
        void d() { rest.getForObject(other.url(), X.class); }
        void e() { rest.getForObject(strange(1), X.class); }
        void f() { rest.getForObject(fixed(1), X.class); }
        void g() { rest.getForObject(over(id()), X.class); }
        String over(String path) { return "http://over" + path; }
        String over(Long id) { return "http://over/" + id; } }"#;
    let files = [
        ("svc/Client.java", client),
        (
            "svc/Urls.java",
            r#"package p; class Urls { String of(int n) { return "http://of"; }
            static String fixed(int n) { return "http://fixed"; } String strange(int n) { return "http://strange"; } }"#,
        ),
        (
            "svc/Base.java",
            r#"package p; class Base { String inherited(int n) { return "http://base"; } }"#,
        ),
        (
            "svc/FileSettings.java",
            r#"package p; class FileSettings implements Settings { public String url() { return "http://settings"; } }"#,
        ),
        (
            "svc/Settings.java",
            "package p; interface Settings { String url(); }",
        ),
        ("svc/Other.java", "package p; class Other { int n; }"),
    ];
    let expected = [
        "http://of",
        "http://base",
        "http://settings",
        "{other.url()}",
        "{strange(1)}",
        "http://fixed",
        // Which overload is not known.
        "{over(id())}",
    ];
    assert_eq!(targets_of_files(&files), expected);
}

/// The generators do not know every method of a text, and drop an unknown value beside a known one.
#[test]
fn unsure_values_stay_holes() {
    let base = r#"String base(int n) { return "http://beta"; }
        String segment(String id) { if (id == null) { return "all"; } return id; }"#;
    for (url, expected) in [
        ("base(n).concat(\"/items\")", URL),
        ("base(n).replace('a', 'b')", "{base(n).replace('a', 'b')}"),
        ("base(n).trim() + \"/items\"", URL),
        (
            "\"http://beta/items/\" + segment(id)",
            "http://beta/items/{segment(id)}",
        ),
    ] {
        assert_eq!(java(url, base)[0], [expected], "{url}");
    }
}

#[test]
fn holes_of_a_python_helper_are_its_own() {
    let base = "def base(svc):\n    return f'http://{svc}'";
    for url in ["base('beta') + '/items'", "base(\"beta\") + \"/items\""] {
        assert_eq!(python(url, base), [[URL], [URL]], "{url}");
    }
}

/// Each service has its own module `urls`.
#[test]
fn python_module_of_the_own_service() {
    let client =
        "import requests\nfrom .urls import find\n\ndef load(n):\n    requests.get(find(n))\n";
    let file = |path: &str, code: &str| (path.to_string(), code.to_string());
    let find = "def find(n):\n    return 'http://beta/items'\n";
    let with_default = "def find(n, v=1):\n    return 'http://a/items'\n";
    for (own, expected) in [(with_default, "http://a/items"), (find, URL)] {
        let other = if own == find { "X = 1\n" } else { find };
        let got = python_targets(&[
            file("a/client.py", client),
            file("a/urls.py", own),
            file("b/urls.py", other),
        ]);
        assert_eq!(got, [expected]);
    }
}
