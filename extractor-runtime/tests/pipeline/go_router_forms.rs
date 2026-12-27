//! Go routes on routers that are not a variable of the same function (#65).
use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate, pass3::pass_module::PerFileModuleConsts,
};

const IMPORTS: &str = "import (\n\t\"net/http\"\n\t\"x.y/a/shop\"\n\t\"github.com/go-chi/chi/v5\"\n\t\"github.com/gin-gonic/gin\"\n)";

/// `GET /path` of every endpoint of the files, which get their package clause and the imports.
fn endpoints(files: &[(&str, &str)]) -> Vec<String> {
    let root = tempfile::tempdir().expect("tempdir");
    std::fs::write(root.path().join("go.mod"), "module x.y/a\n").expect("write");
    let records = files.iter().filter_map(|(path, code)| {
        let package = path.split_once('/').map_or("main", |(package, _)| package);
        let code = format!("package {package}\n\n{IMPORTS}\n\n{code}\n");
        dispatch_syntactic(&code, root.path().join(path).to_str()?).expect("Go parses")
    });
    let ir = evaluate(
        &build_project_ir(records.collect()),
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    );
    let endpoints = ir.endpoints.iter();
    let mut found: Vec<_> = endpoints
        .map(|e| format!("{:?} {}", e.http_method, e.uri))
        .collect();
    found.sort();
    found
}

fn check(cases: &[(&[&str], &[&str])]) {
    for (codes, expected) in cases {
        let names = ["a.go", "b.go", "c.go"];
        let files: Vec<_> = names.into_iter().zip(codes.iter().copied()).collect();
        assert_eq!(endpoints(&files), *expected, "{codes:?}");
    }
}

#[test]
fn handle_func_without_method() {
    let main = |pattern: &str, handler: &str| {
        let code = format!("func main() {{ http.HandleFunc({pattern}, {handler}) }}");
        endpoints(&[("a.go", &code)])
    };
    assert_eq!(main("\"/items\"", "list"), ["GET /items"]);
    assert_eq!(main("\"/items\"", "s.CreateItem"), ["POST /items"]);
    // What a closure calls is not its name.
    let closure = "func(w http.ResponseWriter, r *http.Request) { s.Create(w) }";
    assert_eq!(main("\"/items\"", closure), ["GET /items"]);
    assert_eq!(
        main("\"/items\"", &format!("logged({closure})")),
        ["GET /items"]
    );
    assert!(main("\"CONNECT /items\"", "list").is_empty());
    assert_eq!(main("\"PUT /items\"", "save"), ["PUT /items"]);
    assert_eq!(main("\"shop.example.com/items\"", "list"), ["GET /items"]);
    assert!(main("cfg.Path", "list").is_empty());
    assert!(main("cfg.Path + \"/items\"", "list").is_empty());
}

#[test]
fn router_that_a_function_returns_is_mounted() {
    let mount = |child: &str| {
        format!("func main() {{\n\tr := chi.NewRouter()\n\tr.Mount(\"/shop\", {child})\n}}")
    };
    let sub = "func routes() http.Handler {\n\tr := chi.NewRouter()\n\tr.Get(\"/items\", h)\n\treturn r\n}";
    let exported = sub.replace("routes", "Routes");
    let own = mount("routes()");
    check(&[(&[&own, sub], &["GET /shop/items"])]);
    let other = mount("shop.Routes()");
    let found = endpoints(&[("a.go", &other), ("shop/b.go", &exported)]);
    assert_eq!(found, ["GET /shop/items"]);
    // A function of an unknown package with the same name.
    let unknown = mount("cache.Routes()");
    let found = endpoints(&[("a.go", &unknown), ("shop/b.go", &exported)]);
    assert_eq!(found, ["GET /items"]);
}

#[test]
fn router_in_a_struct_field() {
    let server = "type S struct{ router chi.Router }";
    let group = "type S struct{ router *gin.RouterGroup }";
    let get = "func (s *S) routes() { s.router.Get(\"/items\", h) }";
    let gin_group = "func (s *S) routes() { s.router.GET(\"/items\", h) }";
    let route = "func (s *S) routes() {\n\ts.router.Route(\"/shop\", func(r chi.Router) { r.Get(\"/items\", h) })\n}";
    let other = "type T struct{ router *Cache }";
    let pointer = "func load() {\n\ts := &cache.Client{}\n\ts.router.Get(\"/items\", h)\n}";
    let foreign = "func load(s cache.Client) { s.router.Get(\"/items\", h) }";
    check(&[
        (&[server, get], &["GET /items"]),
        (&[server, route], &["GET /shop/items"]),
        // Its prefix is not known.
        (&[group, gin_group], &[]),
        (&[server, get, other], &[]),
        (&[server, foreign], &[]),
        (&[server, pointer], &[]),
    ]);
}

#[test]
fn router_in_a_package_variable_of_another_file() {
    let shop = "var e = gin.Default()\n\nvar api = e.Group(\"/shop\")";
    let get = "func routes() { api.GET(\"/items\", h) }";
    let hidden = "func load(api *Cache) { api.GET(\"/items\", h) }";
    let typed = "var api *gin.Engine\n\nfunc main() { api = gin.New() }";
    let chained = "var e = gin.Default()\n\nvar api = e.Group(\"/shop\").Group(\"/v1\")";
    let circle = "var api = e.Group(\"/a\")\n\nvar e = api.Group(\"/b\")";
    let other = format!("func load() {{\n\tapi := cache.New()\n\tuse(api)\n}}\n\n{get}");
    let cache = "var api = cache.New()";
    check(&[
        (&[shop, get], &["GET /shop/items"]),
        (&[typed, get], &["GET /items"]),
        (&[shop, hidden], &[]),
        (&[cache, get], &[]),
        (&[shop, &other], &["GET /shop/items"]),
        // Their prefix is not known.
        (&[chained, get], &[]),
        (&[circle, get], &[]),
    ]);
}

#[test]
fn name_of_a_block_hides_the_router() {
    let routes = |body: &str| format!("func routes(r chi.Router) {{\n\t{body}\n}}");
    let range = routes("for _, r := range xs {\n\t\tr.Get(\"/items\", h)\n\t}");
    let switch = routes("switch r := v.(type) {\n\tcase *Cache:\n\t\tr.Get(\"/items\", h)\n\t}");
    let case = routes("switch r := v.(type) {\n\tcase chi.Router:\n\t\tr.Get(\"/items\", h)\n\t}");
    let literal = routes("if ok {\n\t\tr := Cache{}\n\t\tr.Get(\"/items\", h)\n\t}");
    let with = routes("if ok {\n\t\tr := r.With(auth)\n\t\tr.Get(\"/items\", h)\n\t}");
    let routers =
        routes("for _, r := range []chi.Router{r, r.With(auth)} {\n\t\tr.Get(\"/items\", h)\n\t}");
    let after = routes("for _, r := range xs {\n\t\tuse(r)\n\t}\n\tr.Get(\"/items\", h)");
    let mux = "func routes(m *http.ServeMux) {\n\tswitch m := v.(type) {\n\tcase *http.ServeMux:\n\t\tm.HandleFunc(\"GET /items\", h)\n\t}\n}";
    check(&[
        (&[&range], &[]),
        (&[&switch], &[]),
        (&[&literal], &[]),
        (&[&case], &["GET /items"]),
        (&[&with], &["GET /items"]),
        (&[&routers], &["GET /items"]),
        (&[mux], &["GET /items"]),
        (&[&after], &["GET /items"]),
    ]);
}

#[test]
fn local_group_with_the_name_of_a_package_router() {
    let package = "var api = gin.Default()\n\nfunc main() { api.Run() }";
    let users = "func users() {\n\te := gin.New()\n\tbase := e.Group(\"/shop\")\n\tapi := base.Group(\"/v1\")\n\tapi.GET(\"/items\", h)\n}";
    check(&[(&[package, users], &["GET /shop/v1/items"])]);
}

#[test]
fn group_of_a_field() {
    let server = "type S struct{ e *gin.Engine }";
    // Known limit, but it must end.
    let own = "func load(e *Cache) {\n\tif ok {\n\t\te := e.Group(\"/shop\")\n\t\te.GET(\"/items\", h)\n\t}\n}";
    let group = |parameter: &str| {
        format!(
            "func load(s {parameter}) {{\n\tapi := s.e.Group(\"/shop\")\n\tv1 := api.Group(\"/v1\")\n\tv1.GET(\"/items\", h)\n}}"
        )
    };
    check(&[
        (&[server, &group("*S")], &["GET /shop/v1/items"]),
        (&[server, own], &[]),
        // Its field `e` may be anything.
        (&[server, &group("cache.Client")], &[]),
    ]);
}

#[test]
fn mount_in_a_test_file_serves_nothing() {
    let sub = "func routes() http.Handler {\n\tr := chi.NewRouter()\n\tr.Get(\"/items\", h)\n\treturn r\n}";
    let test = "func TestRoutes(t *testing.T) {\n\tr := chi.NewRouter()\n\tr.Mount(\"/test\", routes())\n}";
    let found = endpoints(&[("a.go", sub), ("a_test.go", test)]);
    assert_eq!(found, ["GET /items"]);
}
