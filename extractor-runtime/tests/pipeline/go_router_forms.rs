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

pub(super) fn check(cases: &[(&[&str], &[&str])]) {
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

/// `main` with a chi router `r` and `body`.
pub(super) fn chi_main(body: &str) -> String {
    format!("func main() {{\n\tr := chi.NewRouter()\n\t{body}\n}}")
}

const USERS: &str = "func users(r chi.Router) { r.Get(\"/u\", h) }";
const TYPES: &str = "type A struct{}\ntype B struct{}\nfunc (a *A) users(r chi.Router) { r.Get(\"/u\", h) }\nfunc (b *B) items(r chi.Router) { r.Get(\"/i\", h) }";

#[test]
fn helper_gets_the_router_of_the_closure() {
    let in_closure = |call: &str| format!("r.Route(\"/p\", func(r chi.Router) {{ {call} }})");
    let one = chi_main(&in_closure("users(r)"));
    let two = chi_main(&format!(
        "users(r)\n{}\n{}",
        in_closure("users(r)"),
        in_closure("r.Route(\"/q\", func(s chi.Router) { users(s) })")
    ));
    let outer = chi_main("r.Route(\"/p\", func(s chi.Router) { users(r) })");
    let method = chi_main(&format!("a := &A{{}}\n{}", in_closure("a.users(r)")));
    let recursive = "func users(r chi.Router) {\n\tr.Get(\"/u\", h)\n\tr.Group(func(r chi.Router) { users(r) })\n}";
    check(&[
        (&[&one, USERS], &["GET /p/u"]),
        (&[&two, USERS], &["GET /p/q/u", "GET /p/u", "GET /u"]),
        (&[&outer, USERS], &["GET /u"]),
        (&[&method, TYPES], &["GET /i", "GET /p/u"]),
        (&[&one, recursive], &["GET /p/u"]),
    ]);
}

#[test]
fn function_in_place_of_the_closure() {
    let nested = "r.Route(\"/a\", func(r chi.Router) { r.With(mw).Route(\"/p\", users) })";
    let methods = "a, b := &A{}, &B{}\n\tr.Route(\"/a\", a.users)\n\tr.Route(\"/b\", b.items)";
    let hidden = "func other(r chi.Router, users func(chi.Router)) {\n\tr.Route(\"/p\", users)\n}";
    check(&[
        (&[&chi_main("r.Route(\"/p\", users)"), USERS], &["GET /p/u"]),
        (&[&chi_main("r.Group(users)"), USERS], &["GET /u"]),
        (&[&chi_main(nested), USERS], &["GET /a/p/u"]),
        (&[&chi_main(methods), TYPES], &["GET /a/u", "GET /b/i"]),
        (&[&chi_main("r.Route(cfg.Base, users)"), USERS], &["GET /u"]),
        (&[hidden, USERS], &["GET /u"]),
    ]);
}

#[test]
fn helpers_of_one_name_in_two_packages() {
    let main = |body: &str| {
        let code = chi_main(body).replace("chi.NewRouter()", "gin.New()");
        let shop = "func Routes(g *gin.RouterGroup) { g.GET(\"/s\", h) }";
        let other = shop.replace("/s", "/o");
        endpoints(&[("a.go", &code), ("shop/r.go", shop), ("other/r.go", &other)])
    };
    let groups = "a := r.Group(\"/a\")\n\tshop.Routes(a)";
    assert_eq!(main(groups), ["GET /a/s", "GET /o"]);
}

#[test]
fn receivers_of_a_closure() {
    let inside =
        |body: &str| chi_main(&format!("r.Route(\"/a\", func(r chi.Router) {{ {body} }})"));
    let closure = |path: &str| format!("func(r chi.Router) {{ r.Get(\"{path}\", h) }}");
    let (x, y) = (closure("/x"), closure("/y"));
    let with = inside(&format!("r.\n\t\tWith(mw).\n\t\tRoute(\"/p\", {x})"));
    let chained = inside(&format!("r.Route(\"/p\", {x}).Route(\"/q\", {y})"));
    let sub = "s := chi.NewRouter()\n\ts.Get(\"/x\", h)\n\tr.With(mw).Mount(\"/p\", s)";
    check(&[
        (&[&with], &["GET /a/p/x"]),
        (&[&chained], &["GET /a/p/q/y", "GET /a/p/x"]),
        (&[&inside(sub)], &["GET /a/p/x"]),
    ]);
}

#[test]
fn passed_routers_of_other_forms() {
    let mounted = "func sub(r chi.Router) http.Handler {\n\tr.Get(\"/u\", h)\n\treturn r\n}";
    let named_group = "type H struct{}\nfunc (x *H) Group(r chi.Router) { r.Get(\"/u\", h) }";
    let in_group = "x := &H{}\n\tr.Route(\"/p\", func(r chi.Router) { x.Group(r) })";
    let unknown = "r.Route(\"/p\", users)\n\tr.Route(cfg.Base, users)";
    let nested =
        |path: &str, inner: &str| format!("r.Route(\"{path}\", func(r chi.Router) {{ {inner} }})");
    let group = |inner: &str| format!("r.Group(func(r chi.Router) {{ {inner} }})");
    let deep = nested(
        "/b",
        &nested("/c", &group(&nested("/d", "r.Get(\"/u\", h)"))),
    );
    let deep = format!("func users(r chi.Router) {{\n\t{deep}\n}}");
    let setup = nested("/v", &nested("/a", &group("users(r)")));
    let setup = format!(
        "func setup(r chi.Router) {{\n\t{setup}\n}}\n{}",
        chi_main("setup(r)")
    );
    check(&[
        (
            &[&chi_main("r.Mount(\"/p\", sub(chi.NewRouter()))"), mounted],
            &["GET /p/u"],
        ),
        (&[&chi_main(in_group), named_group], &["GET /p/u"]),
        (&[&chi_main(unknown), USERS], &["GET /p/u", "GET /u"]),
        (&[&setup, &deep], &["GET /v/a/b/c/d/u"]),
    ]);
}

#[test]
fn names_that_closures_declare_again() {
    let handler = |package: &str, path: &str| {
        let code = format!(
            "type Handler struct{{}}\nfunc New() *Handler {{ return &Handler{{}} }}\nfunc (x *Handler) Routes(r chi.Router) {{ r.Get(\"{path}\", h) }}"
        );
        (format!("{package}/r.go"), code)
    };
    let (shop, shop_code) = handler("shop", "/me");
    let (other, other_code) = handler("other", "/open");
    let main = |body: &str| {
        let main = chi_main(body).replace("other.", "o.");
        let main = format!("import o \"x.y/a/other\"\n{main}");
        endpoints(&[("a.go", &main), (&shop, &shop_code), (&other, &other_code)])
    };
    let part = |path: &str, new: &str| {
        format!(
            "r.Route(\"{path}\", func(r chi.Router) {{\n\t\th := {new}.New()\n\t\th.Routes(r)\n\t}})\n\t"
        )
    };
    // Which type `h` has where is not known: no prefix of the other closure.
    let two = main(&(part("/a", "shop") + &part("/b", "other")));
    assert_eq!(two, ["GET /me", "GET /open"]);
    assert_eq!(main(&part("/a", "shop")), ["GET /a/me", "GET /open"]);
    let outer = "h := shop.New()\n\tr.Route(\"/a\", h.Routes)\n\tr.Route(\"/b\", h.Routes)";
    assert_eq!(main(outer), ["GET /a/me", "GET /b/me", "GET /open"]);
    let new = "r.Route(\"/p\", func(r chi.Router) {\n\t\tr := chi.NewRouter()\n\t\tusers(r)\n\t})";
    let api = "type API interface{ GET(string, any) }\nfunc setup(e *gin.Engine, g API) { g.GET(\"/x\", h) }";
    let typed = "func main() {\n\te := gin.New()\n\tg := e.Group(\"/api\")\n\tsetup(e, g)\n}";
    check(&[
        (&[&chi_main(new), USERS], &["GET /u"]),
        (&[&format!("{typed}\n{api}")], &["GET /api/x"]),
    ]);
}
