//! Constants read as attributes of an imported module, also of `django.conf.settings` (#198).

use super::python_attributes::evaluated;

const DJANGO: &str = "from django.conf import settings";
const URL: &str = "settings.BETA_URL + '/items'";

/// The targets of `a/app/views.py`, whose service `a` and another one `b` have the settings
/// module `shop.settings` with different values.
fn targets(views: &str) -> Vec<String> {
    let setup = "import os\nos.environ.setdefault('DJANGO_SETTINGS_MODULE', 'shop.settings')\n";
    let ir = evaluated(&[
        ("r/a/manage.py", setup),
        ("r/a/shop/settings.py", "BETA_URL = 'http://beta'\n"),
        ("r/a/app/views.py", views),
        ("r/b/manage.py", setup),
        (
            "r/b/shop/settings.py",
            "BETA_URL = 'http://other'\nONLY_B = 'http://b'\n",
        ),
    ]);
    let calls = ir.restcalls.into_iter();
    calls.map(|call| call.target_uri).collect()
}

fn view(import: &str, url: &str) -> String {
    format!("import requests\n{import}\n\ndef go():\n    requests.get({url})\n")
}

#[test]
fn constant_of_the_own_module() {
    for (import, url) in [
        (DJANGO, URL),
        (DJANGO, "f'{settings.BETA_URL}/items'"),
        ("from shop import settings", URL),
        ("import shop.settings", "shop.settings.BETA_URL + '/items'"),
        ("import shop.settings as cfg", "cfg.BETA_URL + '/items'"),
        (
            "from django.conf import settings\nURL = settings.BETA_URL + '/items'",
            "URL",
        ),
    ] {
        assert_eq!(
            targets(&view(import, url)),
            ["http://beta/items"],
            "{import}"
        );
    }
}

#[test]
fn constant_of_another_service_stays_unknown() {
    let found = targets(&view(DJANGO, "settings.ONLY_B + '/items'"));
    assert_eq!(found, ["{settings.ONLY_B}/items"]);
}

#[test]
fn another_object_with_the_name_of_the_module() {
    for body in [
        "def go(settings):\n    requests.get(<URL>)\n",
        "def go():\n    settings = load()\n    requests.get(<URL>)\n",
        "def go():\n    for settings in load():\n        requests.get(<URL>)\n",
        "def go():\n    with load() as settings:\n        requests.get(<URL>)\n",
        "settings.BETA_URL = load()\ndef go():\n    requests.get(<URL>)\n",
        "class settings:\n    BETA_URL = load()\ndef go():\n    requests.get(<URL>)\n",
        "settings = load()\ndef go():\n    requests.get(<URL>)\n",
        "def go(self):\n    requests.get(self.<URL>)\n",
    ] {
        let body = body.replace("<URL>", URL);
        let found = targets(&format!("import requests\n{DJANGO}\n{body}"));
        let is_known = found.iter().any(|url| url.contains("http"));
        assert!(!is_known && found.len() == 1, "{body}: {found:?}");
    }
}

#[test]
fn value_at_the_end_of_the_module() {
    let views = "import requests\nimport conf\nURL = conf.BASE + '/x'\n\ndef go():\n    \
                 requests.get(conf.BASE + '/items')\n    requests.get(URL)\n";
    let hosts = [
        ("a/hosts.py", "HOST = 'http://a'\n"),
        ("b/hosts.py", "HOST = 'http://b'\n"),
    ];
    let sum = "from hosts import HOST\nBASE = HOST + '/api'\n";
    let text = "from hosts import HOST\nBASE = f'{HOST}/api'\n";
    for (service, conf) in [("a", sum), ("b", sum), ("a", text), ("b", text)] {
        let [conf_path, views_path] = ["conf", "views"].map(|file| format!("{service}/{file}.py"));
        let own = [(conf_path.as_str(), conf), (views_path.as_str(), views)];
        let ir = evaluated(&[&hosts[..], &own].concat());
        let targets: Vec<_> = ir.restcalls.iter().map(|c| c.target_uri.as_str()).collect();
        let expected = ["items", "x"].map(|end| format!("http://{service}/api/{end}"));
        assert_eq!(targets, expected, "{conf}");
    }
    let conf = "from .defaults import *\nBASE = 'http://a'\n";
    let ir = evaluated(&[("a/conf.py", conf), ("a/views.py", views)]);
    assert_eq!(ir.restcalls[0].target_uri, "http://a/items");
    // The second value is not known.
    for again in [
        "BASE += '/v2'",
        "BASE = load() + '/v2'",
        "from .local import BASE",
        "try:\n    from .local import *\nexcept ImportError:\n    pass",
    ] {
        let conf = format!("BASE = 'http://a'\n{again}\n");
        let ir = evaluated(&[("a/conf.py", &conf), ("a/views.py", views)]);
        assert_eq!(ir.restcalls[0].target_uri, "{conf.BASE}/items", "{again}");
    }
}
