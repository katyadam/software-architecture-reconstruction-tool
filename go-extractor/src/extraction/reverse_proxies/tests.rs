use super::routes_with;
use crate::extraction::{extract_syntactic, resolve_package_constants};
use models::RouteTarget;
use models::ir::project::TypedFileRecord;

const IMPORTS: &str = "import (\n\t\"fmt\"\n\t\"net/http\"\n\t\"net/http/httputil\"\n\t\"net/url\"\n\t\"os\"\n\n\t\"gw/config\"\n\t\"gw/proxy\"\n)\n";

/// `path -> target` of each route, sorted. `files`: path below the module and code, without the
/// imports.
fn routes(files: &[(&str, &str)]) -> Vec<String> {
    let code = |(path, code): &(&str, &str)| {
        let package = path.rsplit_once('/').map_or("main", |(dir, _)| dir);
        (
            format!("p/{path}"),
            format!("package {package}\n\n{IMPORTS}\n{code}\n"),
        )
    };
    let files: Vec<(String, String)> = files.iter().map(code).collect();
    let records = files.iter().map(|(p, c)| extract_syntactic(c, p).unwrap());
    let mut records: Vec<TypedFileRecord> = records.map(Into::into).collect();
    resolve_package_constants(&mut records);
    let found = routes_with(&records, |path| match path.to_str()? {
        "p/go.mod" => Some("module gw\n".to_string()),
        path => Some(files.iter().find(|(p, _)| p == path)?.1.clone()),
    });
    let mut found: Vec<String> = found
        .iter()
        .map(|r| match &r.target {
            RouteTarget::Url(url) => format!("{} -> {url}", r.path.as_deref().unwrap_or("*")),
            other => panic!("{other}"),
        })
        .collect();
    found.sort();
    found
}

/// The routes of one function body.
fn body(code: &str) -> Vec<String> {
    routes(&[(
        "main.go",
        &format!("func run(r *gin.Engine) {{\n{code}\n}}"),
    )])
}

const WRAPPER: &str = "func New(target string) gin.HandlerFunc {\n\turl, err := url.Parse(target)\n\tproxy := httputil.NewSingleHostReverseProxy(url)\n\treturn func(ctx *gin.Context) {\n\t\tproxy.Director = func(req *http.Request) {\n\t\t\treq.URL.Host = url.Host\n\t\t\treq.URL.Path = ctx.Param(\"path\")\n\t\t}\n\t\tproxy.ServeHTTP(ctx.Writer, ctx.Request)\n\t}\n}";
const CONFIG: &str = "type Config struct {\n\tServices *Services\n}\n\ntype Services struct {\n\tAuthURL string `mapstructure:\"AUTH_SERVICE_URL\"`\n\tOrderURL string\n\tOpen string\n}\n\nfunc Load() *Config {\n\treturn &Config{Services: &Services{OrderURL: os.Getenv(\"ORDERS\"), Open: other()}}\n}";

#[test]
fn targets_in_place() {
    for (target, want) in [
        ("\"http://auth:80\"", "http://auth:80"),
        ("os.Getenv(\"AUTH\")", "${AUTH}"),
        (
            "\"http://\" + os.Getenv(\"HOST\") + \":80\"",
            "http://${HOST}:80",
        ),
        (
            "fmt.Sprintf(\"http://%s:%d\", \"auth\", 80)",
            "http://auth:80",
        ),
    ] {
        let got = body(&format!(
            "u, _ := url.Parse({target})\nr.Any(\"/a/*p\", gin.WrapH(httputil.NewSingleHostReverseProxy(u)))"
        ));
        assert_eq!(got, [format!("/a/*p -> {want}")], "{target}");
    }
}

#[test]
fn rewriters() {
    for (literal, want) in [
        (
            "Director: func(req *http.Request) { req.URL.Host = \"auth:80\" }",
            vec!["* -> auth:80"],
        ),
        (
            "Rewrite: func(pr *httputil.ProxyRequest) { pr.SetURL(u) }",
            vec!["* -> http://b"],
        ),
        (
            "Rewrite: func(pr *httputil.ProxyRequest) { pr.Out.URL.Host = u.Host }",
            vec!["* -> http://b"],
        ),
        (
            "Director: func(req *http.Request) { req.URL.Host = req.Host }",
            vec![],
        ),
        (
            "Director: func(req *http.Request) { req.Host = \"auth\" }",
            vec![],
        ),
        (
            "Director: func(req *http.Request) { other.URL.Host = \"auth\" }",
            vec![],
        ),
        ("Transport: t", vec![]),
    ] {
        let code = format!(
            "u, _ := url.Parse(\"http://b\")\np := &httputil.ReverseProxy{{{literal}}}\nserve(p)"
        );
        assert_eq!(body(&code), want, "{literal}");
    }
    let replaced =
        "p := httputil.NewSingleHostReverseProxy(&url.URL{Scheme: \"http\", Host: \"a\"})\n";
    let director = "p.Director = func(req *http.Request) { req.URL.Host = \"b\" }";
    assert_eq!(body(replaced), ["* -> a"]);
    assert_eq!(body(&format!("{replaced}{director}")), ["* -> b"]);
}

#[test]
fn each_caller_keeps_its_path() {
    let main = "func run(r *gin.Engine) {\n\ta := proxy.New(\"http://a\")\n\tb := proxy.New(\"http://b\")\n\tr.Any(\"/b/*p\", b)\n\tapi := r.Group(\"/api\")\n\tapi.Any(\"/a/*p\", a)\n\tr.Any(\"/c/*p\", proxy.New(os.Getenv(\"C\")))\n\tproxy.New(unknown())\n}";
    let got = routes(&[("main.go", main), ("proxy/p.go", WRAPPER)]);
    assert_eq!(
        got,
        [
            "/api/a/*p -> http://a",
            "/b/*p -> http://b",
            "/c/*p -> ${C}"
        ]
    );
}

#[test]
fn unrelated_function_of_the_same_name() {
    let main = "func New(target string) {}\n\nfunc run() {\n\tNew(\"http://a\")\n\tother.New(\"http://b\")\n}";
    assert!(routes(&[("main.go", main), ("proxy/p.go", WRAPPER)]).is_empty());
}

#[test]
fn config_fields_through_a_constructor() {
    let main = "type Gateway struct {\n\tcfg *config.Services\n}\n\nfunc NewGateway(cfg *config.Services) *Gateway {\n\treturn &Gateway{cfg: cfg}\n}\n\nfunc (g *Gateway) Route(r *gin.Engine) {\n\tauth := proxy.New(g.cfg.AuthURL)\n\tr.Any(\"/auth/*p\", auth)\n\tr.Any(\"/orders/*p\", proxy.New(g.cfg.OrderURL))\n\tr.Any(\"/open/*p\", proxy.New(g.cfg.Open))\n}";
    let files = [
        ("main.go", main),
        ("proxy/p.go", WRAPPER),
        ("config/c.go", CONFIG),
    ];
    assert_eq!(
        routes(&files),
        ["/auth/*p -> ${AUTH_SERVICE_URL}", "/orders/*p -> ${ORDERS}"]
    );
    let load = "func run() {\n\tcfg := config.Load()\n\tproxy.New(cfg.Services.AuthURL)\n}";
    let files = [
        ("main.go", load),
        ("proxy/p.go", WRAPPER),
        ("config/c.go", CONFIG),
    ];
    assert_eq!(routes(&files), ["* -> ${AUTH_SERVICE_URL}"]);
}

#[test]
fn field_with_two_values_is_unknown() {
    let code = "type P struct {\n\tto string\n}\n\nfunc build(to string) *P {\n\treturn &P{to: to}\n}\n\nfunc (p *P) serve() {\n\tu, _ := url.Parse(p.to)\n\thttputil.NewSingleHostReverseProxy(u)\n}\n\nfunc run() {\n\tbuild(\"http://a\")\n}";
    assert_eq!(routes(&[("main.go", code)]), ["* -> http://a"]);
    let twice = code.replace(
        "\tbuild(\"http://a\")",
        "\tbuild(\"http://a\")\n\tbuild(\"http://b\")",
    );
    assert!(routes(&[("main.go", &twice)]).is_empty());
}

#[test]
fn variables() {
    let proxy = "u, _ := url.Parse(to)\nhttputil.NewSingleHostReverseProxy(u)";
    assert_eq!(
        body(&format!("var to = \"http://a\"\n{proxy}")),
        ["* -> http://a"]
    );
    assert_eq!(
        body(&format!("var to string\nto = \"http://a\"\n{proxy}")),
        ["* -> http://a"]
    );
    let twice = format!("to := \"http://a\"\nif x {{\n\tto = \"http://b\"\n}}\n{proxy}");
    assert!(body(&twice).is_empty());
    let shadowed = format!("to := \"http://a\"\nfor _, to := range list {{\n{proxy}\n}}");
    assert!(body(&shadowed).is_empty());
    let global = |rest: &str| {
        let code = format!("var to = os.Getenv(\"TO\")\n\nfunc run() {{\n{proxy}\n}}\n{rest}");
        routes(&[("main.go", &code)])
    };
    assert_eq!(global(""), ["* -> ${TO}"]);
    assert!(global("\nfunc init() {\n\tto = \"x\"\n}").is_empty());
}

#[test]
fn registrations() {
    let on = |code: &str| {
        body(&format!(
            "u, _ := url.Parse(\"http://a\")\np := httputil.NewSingleHostReverseProxy(u)\n{code}"
        ))
    };
    for (code, want) in [
        ("http.Handle(\"/x/\", http.StripPrefix(\"/x\", p))", "/x/"),
        (
            "mux := http.NewServeMux()\nmux.HandleFunc(\"GET /x\", func(w W, r *R) { p.ServeHTTP(w, r) })",
            "/x",
        ),
        (
            "s := r.PathPrefix(\"/api\").Subrouter()\ns.PathPrefix(\"/x\").Handler(p)",
            "/api/x",
        ),
        (
            "r.Route(\"/api\", func(r chi.Router) { r.Handle(\"/x/*\", p) })",
            "/api/x/*",
        ),
        ("r.Any(prefix, p)", "*"),
        ("r.Group(\"/api\").Any(prefix, p)", "*"),
        ("s.api.Any(\"/x\", p)", "*"),
        (
            "s := r.PathPrefix(\"/api\").Subrouter()\ns.Path(\"/x\").Handler(p)",
            "/api/x",
        ),
        (
            "s := chi.NewRouter()\ns.Handle(\"/x\", p)\nr.Mount(\"/api\", s)",
            "*",
        ),
        ("http.Handle(\"/x/\", wrap(\"/log\", p))", "/x/"),
        // Made from itself: no end without a limit.
        (
            "var g *gin.RouterGroup\ng = g.Group(\"/g\")\ng.Any(\"/x\", p)",
            "*",
        ),
    ] {
        assert_eq!(on(code), [format!("{want} -> http://a")], "{code}");
    }
}

#[test]
fn other_libraries_give_nothing() {
    let code = "elastic.SetURL(\"http://a\")\nother.NewSingleHostReverseProxy(\"http://a\")\np := fasthttp.ReverseProxy{Director: func(req *R) { req.URL.Host = \"a\" }}";
    assert!(body(code).is_empty());
}

#[test]
fn proxies_of_one_name_stay_apart() {
    let one = |path: &str, host: &str| {
        format!(
            "r.Any(\"{path}\", func(c *gin.Context) {{\nu, _ := url.Parse(\"{host}\")\np := httputil.NewSingleHostReverseProxy(u)\np.Director = func(req *http.Request) {{ req.URL.Host = u.Host }}\np.ServeHTTP(c.Writer, c.Request)\n}})\n"
        )
    };
    let code = one("/a", "http://a") + &one("/b", "http://b");
    assert_eq!(body(&code), ["/a -> http://a", "/b -> http://b"]);
}

#[test]
fn proxy_to_one_target_from_a_function() {
    let code = "func auth() http.Handler {\n\tu, _ := url.Parse(`http://a`)\n\treturn httputil.NewSingleHostReverseProxy(u)\n}\n\nfunc run() {\n\thttp.Handle(\"/a/\", auth())\n}";
    assert_eq!(routes(&[("main.go", code)]), ["/a/ -> http://a"]);
}

#[test]
fn values_that_code_changes_later() {
    let proxy = "httputil.NewSingleHostReverseProxy(u)";
    let host = |code: &str| body(&format!("{code}\n{proxy}"));
    assert_eq!(
        host("u := &url.URL{Scheme: \"http\"}\nu.Host = \"a\""),
        ["* -> a"]
    );
    for change in [
        "if debug {\nu.Host = \"b\"\n}",
        "u.Host = \"b\"",
        "for _, u = range all {\n}",
        "fill(&u)",
    ] {
        for made in ["url.Parse(\"http://a\")", "&url.URL{Host: \"a\"}, 0"] {
            let code = format!("u, _ := {made}\n{change}");
            let want: &[&str] = match (made.starts_with('&'), change) {
                (true, "fill(&u)") => &["* -> a"],
                _ => &[],
            };
            assert_eq!(host(&code), want, "{code}");
        }
    }
    let sibling =
        "f := func() {\nu := &url.URL{}\nu.Host = \"b\"\n}\nu, _ := url.Parse(\"http://a\")";
    assert_eq!(host(sibling), ["* -> http://a"]);
    let hidden = "u, _ := url.Parse(\"http://a\")\nselect {\ncase u := <-updates:\nhttputil.NewSingleHostReverseProxy(u)\n}";
    assert!(body(hidden).is_empty());
    let parameter = |rest: &str| {
        let code = format!(
            "func make1(to string) {{\n{rest}\nu, _ := url.Parse(to)\n{proxy}\n}}\n\nfunc run() {{\n\tmake1(\"http://a\")\n}}"
        );
        routes(&[("main.go", &code)])
    };
    assert_eq!(parameter(""), ["* -> http://a"]);
    assert!(parameter("to = os.Getenv(to)").is_empty());
    let config = ("config/c.go", "var To = \"http://a\"");
    let main = |rest: &str| {
        let code = format!("func run() {{\n{rest}\nu, _ := url.Parse(config.To)\n{proxy}\n}}");
        routes(&[("main.go", &code), config])
    };
    assert_eq!(main(""), ["* -> http://a"]);
    assert!(main("config.To = os.Getenv(\"TO\")").is_empty());
}

#[test]
fn list_of_structs_leaves_a_field_unknown() {
    let code = "type B struct {\n\tto string\n}\n\nfunc (b *B) serve() {\n\tu, _ := url.Parse(b.to)\n\thttputil.NewSingleHostReverseProxy(u)\n}\n\nvar one = B{to: \"http://a\"}\n";
    assert_eq!(routes(&[("main.go", code)]), ["* -> http://a"]);
    let list = format!("{code}\nvar all = []B{{{{to: \"http://b\"}}}}\n");
    assert!(routes(&[("main.go", &list)]).is_empty());
}

#[test]
fn callers_outside_plain_statements() {
    let main = "var auth = proxy.New(\"http://a\")\n\nfunc run() {\n\tall[\"b\"] = proxy.New(\"http://b\")\n}";
    let got = routes(&[("main.go", main), ("proxy/p.go", WRAPPER)]);
    assert_eq!(got, ["* -> http://a", "* -> http://b"]);
}

#[test]
fn literals_that_do_not_say_the_whole_value() {
    let code = "type B struct {\n\tto string\n}\n\ntype Bs []B\n\nfunc (b *B) serve() {\n\tu, _ := url.Parse(b.to)\n\thttputil.NewSingleHostReverseProxy(u)\n}\n\nvar one = B{to: \"http://a\"}\n";
    assert_eq!(routes(&[("main.go", code)]), ["* -> http://a"]);
    for other in [
        "var all = Bs{{to: \"http://b\"}}",
        "func run() {\n\tfor _, b := range all {\n\t\tb.to = lookup()\n\t}\n}",
        "func run() {\n\tb := B{}\n\tyaml.Unmarshal(text, &b)\n}",
    ] {
        let code = format!("{code}\n{other}\n");
        assert!(routes(&[("main.go", &code)]).is_empty(), "{other}");
    }
}

#[test]
fn tag_below_another_tag_is_no_whole_name() {
    let of = |tag: &str| {
        let code = format!(
            "type Config struct {{\n\tAuth Service {tag}\n}}\n\ntype Service struct {{\n\tHost string `mapstructure:\"host\"`\n}}\n\nfunc run(c *Config) {{\n\thttputil.NewSingleHostReverseProxy(&url.URL{{Host: c.Auth.Host}})\n}}"
        );
        routes(&[("main.go", &code)])
    };
    assert_eq!(of(""), ["* -> ${HOST}"]);
    assert!(of("`mapstructure:\"auth\"`").is_empty());
    assert!(of("`envPrefix:\"AUTH_\"`").is_empty());
}

#[test]
fn later_rewriters() {
    let on = |rest: &str| body(&format!("a := &url.URL{{Host: \"a\"}}\n{rest}"));
    let to_b = "func(req *http.Request) { req.URL.Host = \"b\" }";
    let made = "p := httputil.NewSingleHostReverseProxy(a)\n";
    assert!(on(&format!("{made}p.Director = director(b)")).is_empty());
    let branch = format!("{made}if canary {{\np.Director = {to_b}\n}}");
    assert_eq!(on(&branch), ["* -> a", "* -> b"]);
    let field = format!("s.p = httputil.NewSingleHostReverseProxy(a)\ns.p.Director = {to_b}");
    assert_eq!(on(&field), ["* -> b"]);
    let wrapped =
        format!("{made}old := p.Director\np.Director = func(req *http.Request) {{ old(req) }}");
    assert_eq!(on(&wrapped), ["* -> a"]);
}

#[test]
fn closure_hides_a_function() {
    let main = "func newProxy(to string) http.Handler {\n\tu, _ := url.Parse(to)\n\treturn httputil.NewSingleHostReverseProxy(u)\n}\n\nfunc run() {\n\tnewProxy := func(to string) http.Handler { return stub(to) }\n\tnewProxy(\"http://a\")\n}";
    assert!(routes(&[("main.go", main)]).is_empty());
}

/// Handles `prefix` and `base` of a loop over `table`.
fn in_loop(table: &str, head: &str, base: &str) -> String {
    format!(
        "for {head} := range {table} {{\nu, _ := url.Parse({base})\np := &httputil.ReverseProxy{{Rewrite: func(r *httputil.ProxyRequest) {{ r.SetURL(u) }}}}\nhttp.Handle(\"/\"+prefix+\"/\", http.StripPrefix(\"/\"+prefix, p))\n}}"
    )
}

const TABLE: &str =
    "map[string]string{\"a\": \"http://a\", \"b\": os.Getenv(\"B\"), \"d\": lookup()}";
const ROUTES: [&str; 2] = ["/a/ -> http://a", "/b/ -> ${B}"];

#[test]
fn each_entry_keeps_its_prefix() {
    let head = "prefix, base";
    assert_eq!(body(&in_loop(TABLE, head, "base")), ROUTES);
    let local = format!("routes := {TABLE}\n{}", in_loop("routes", head, "base"));
    assert_eq!(body(&local), ROUTES);
    let passed = format!(
        "func add(routes map[string]string) {{\n{}\n}}\n\nfunc run() {{\n\tadd({TABLE})\n}}",
        in_loop("routes", head, "base")
    );
    assert_eq!(routes(&[("main.go", &passed)]), ROUTES);
    let config = format!("var Routes = {TABLE}");
    let main = format!(
        "func run() {{\n{}\n}}",
        in_loop("config.Routes", head, "base")
    );
    let files = [("main.go", main.as_str()), ("config/c.go", &config)];
    assert_eq!(routes(&files), ROUTES);
}

#[test]
fn entries_that_are_structs() {
    let code = |items: &str| {
        let code = in_loop("routes", "_, r", "r.to").replace("prefix", "r.prefix");
        format!(
            "type route struct {{\n\tprefix, to string\n}}\n\nvar routes = {items}\n\nfunc run() {{\n{code}\n}}"
        )
    };
    for items in [
        "[]route{{prefix: \"a\", to: \"http://a\"}, {\"b\", \"http://b\"}}",
        "[]*route{&route{\"a\", \"http://a\"}, {to: \"http://b\", prefix: \"b\"}}",
        "map[int]route{1: {\"a\", \"http://a\"}, 2: {\"b\", \"http://b\"}}",
        "[...]struct{ prefix, to string }{{\"a\", \"http://a\"}, {\"b\", \"http://b\"}}",
    ] {
        let want = ["/a/ -> http://a", "/b/ -> http://b"];
        assert_eq!(routes(&[("main.go", &code(items))]), want, "{items}");
    }
}

#[test]
fn tables_that_are_not_known() {
    let known = "routes := map[string]string{\"a\": \"http://a\"}\n";
    let code = known.to_string() + &in_loop("routes", "prefix, base", "base");
    assert_eq!(body(&code), ["/a/ -> http://a"]);
    let changed = [
        code.replace("u, _ :=", "if prefix == \"a\" {\ncontinue\n}\nu, _ :="),
        code.replace(
            "u, _ :=",
            "if prefix != \"a\" && base != \"\" {\ncontinue\n}\nu, _ :=",
        ),
        code.replace("u, _ :=", "if (off[prefix]) {\ncontinue\n}\nu, _ :="),
        code.replace(
            "u, _ :=",
            "switch {\ncase prefix == \"a\":\ncontinue\n}\nu, _ :=",
        ),
        code.replace("for ", "yaml.Unmarshal(text, &routes)\nfor "),
        code.replace(
            "u, _ :=",
            "prefix := prefix\nif prefix == \"a\" {\ncontinue\n}\nu, _ :=",
        ),
        code.replace("for ", "routes[\"a\"] += other()\nfor "),
        code.replace("u, _ :=", "base = other(base)\nu, _ :="),
        code.replace("for ", "routes[\"a\"] = other()\nfor "),
        code.replace("for ", "delete(routes, other())\nfor "),
        code.replace("for ", "clear(routes)\nfor "),
        code.replace("range routes", "range load()"),
        code.replace("range routes", "range 3"),
    ];
    for code in changed {
        assert!(body(&code).is_empty(), "{code}");
    }
    let config = [
        (
            "config/c.go",
            "var Routes = map[string]string{\"a\": \"http://a\"}",
        ),
        ("config/d.go", "func init() {\n\tRoutes[\"a\"] = other()\n}"),
    ];
    let main = in_loop("config.Routes", "prefix, base", "base");
    let main = format!("func run() {{\n{main}\n}}");
    let found = |rest: &[_]| routes(&[&[("main.go", main.as_str())], rest].concat());
    assert_eq!(found(&config[..1]), ["/a/ -> http://a"]);
    assert!(found(&config).is_empty());
    let checked = code.replace("u, _ :=", "if base == \"\" {\ncontinue\n}\nu, _ :=");
    assert_eq!(body(&checked), ["/a/ -> http://a"]);
}

#[test]
fn helpers_that_choose_entries() {
    let main = "func run() {\n\tfor p, b := range map[string]string{\"/a\": \"http://a\"} {\n\t\tmount(p, b)\n\t}\n}";
    let mount = "func mount(prefix, base string) {\n\tCHECK\n\tu, err := url.Parse(base)\n\thttp.Handle(prefix, httputil.NewSingleHostReverseProxy(u))\n}";
    let found = |main: &str, check: &str, rest: &str| {
        let code = format!("{main}\n\n{}\n\n{rest}", mount.replace("CHECK", check));
        routes(&[("main.go", &code)])
    };
    let skip = "if prefix == \"/b\" {\n\t\treturn\n\t}";
    for check in [
        "",
        "if prefix == \"\" || off {\n\t\treturn\n\t}",
        "log(prefix)",
    ] {
        let log = "func log(text string) {\n\tprintln(text)\n}";
        assert_eq!(found(main, check, log), ["/a -> http://a"], "{check}");
    }
    assert!(found(main, skip, "").is_empty());
    // Through a second helper, which can also call itself.
    let twice = main.replace("mount(", "add(");
    let add = "func add(p, b string) {\n\tadd(p, b)\n\tmount(p, b)\n}";
    assert_eq!(found(&twice, "", add), ["/a -> http://a"]);
    assert!(found(&twice, skip, add).is_empty());
    let method = main
        .replace("run()", "(s *Server) run()")
        .replace("mount(", "s.add(");
    let add = "type Server struct{}\n\nfunc (s *Server) add(p, b string) {\n\tmount(p, b)\n}";
    assert_eq!(found(&method, "", add), ["/a -> http://a"]);
    assert!(found(&method, skip, add).is_empty());
}

#[test]
fn large_and_nested_tables() {
    let entries: String = (0..12)
        .map(|i| format!("\"p{i}\": \"http://h{i}\",\n"))
        .collect();
    let table = format!("routes := map[string]string{{\n{entries}}}\n");
    let one = in_loop("routes", "prefix, base", "base");
    assert_eq!(body(&format!("{table}{one}")).len(), 12);
    let mut nested = in_loop("routes", "prefix, base", "base + x0 + x1 + x2");
    for at in 0..3 {
        nested = format!("for _, x{at} := range t{at} {{\n{nested}\n}}");
    }
    let tables: String = (0..3)
        .map(|at| table.replace("routes", &format!("t{at}")))
        .collect();
    assert!(body(&format!("{table}{tables}{nested}")).len() <= super::MAX_WAYS);
}

#[test]
fn embedded_type_before_the_fields() {
    let code = in_loop("routes", "_, r", "r.to").replace("prefix", "r.prefix");
    let code = format!(
        "type route struct {{\n\tBase\n\tprefix, to string\n}}\n\nvar routes = []route{{{{Base{{}}, \"a\", \"http://a\"}}}}\n\nfunc run() {{\n{code}\n}}"
    );
    assert_eq!(routes(&[("main.go", &code)]), ["/a/ -> http://a"]);
}

#[test]
fn other_names_and_loops_do_not_count() {
    let table = "const base = \"http://a\"\n\nvar routes = map[string]string{\"a\": base}";
    let inner = "for k := range r.Header {\nif k == \"X\" {\ncontinue\n}\n}\nu, _ :=";
    let code = in_loop("routes", "prefix, to", "to").replace("u, _ :=", inner);
    let main = format!("{table}\n\nfunc run() {{\n{code}\n}}");
    let other = "func other() {\n\tbase := map[string]string{}\n\tbase[\"x\"] = \"y\"\n}";
    let test = "func other() {\n\troutes[\"a\"] = \"http://b\"\n}";
    let files = [
        ("main.go", main.as_str()),
        ("o.go", other),
        ("a_test.go", test),
    ];
    assert_eq!(routes(&files), ["/a/ -> http://a"]);
}
