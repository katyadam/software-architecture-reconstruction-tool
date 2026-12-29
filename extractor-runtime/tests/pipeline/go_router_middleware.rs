//! Routes on `r.With(middleware)` of chi (#69).
use super::go_router_forms::{check, chi_main};

#[test]
fn routes_on_a_router_with_middleware() {
    let users = "func users(r chi.Router) { r.Get(\"/x\", h) }";
    for (body, expected) in [
        ("r.With(a).Get(\"/x\", h)", "GET /p/x"),
        ("r.With(a, b).With(c).Get(\"/x\", h)", "GET /p/x"),
        ("r.\n\tWith(a).\n\tGet(\"/x\", h)", "GET /p/x"),
        ("r.With(a).Method(\"PUT\", \"/x\", h)", "PUT /p/x"),
        ("x := r.With(a)\n\tx.Get(\"/x\", h)", "GET /p/x"),
        (
            "x := r.With(a)\n\ty := x.With(b)\n\ty.Get(\"/x\", h)",
            "GET /p/x",
        ),
        ("r := r.With(a)\n\tr.Get(\"/x\", h)", "GET /p/x"),
        ("x := r.With(a)\n\tx.Route(\"/q\", users)", "GET /p/q/x"),
        ("users(r.With(a))", "GET /p/x"),
        ("users(r.\n\tWith(a))", "GET /p/x"),
        (
            "r := chi.NewRouter()\n\tx := r.With(a)\n\tusers(x)",
            "GET /x",
        ),
        (
            "x := r.With(a).Route(\"/v\", f)\n\tx.Route(\"/q\", users)",
            "GET /q/x",
        ),
        ("x := r.With(a)\n\tusers(x)", "GET /p/x"),
        // The closure hides the variable with its parameter.
        (
            "x := r.With(a)\n\tr.Route(\"/q\", func(x chi.Router) { x.Route(\"/s\", users) })",
            "GET /p/q/s/x",
        ),
    ] {
        let main = chi_main(&format!(
            "r.Route(\"/p\", func(r chi.Router) {{\n\t{body}\n\t}})"
        ));
        let users = if body.contains("users") { users } else { "" };
        check(&[(&[&main, users], &[expected])]);
    }
    // `x` is another variable in each closure.
    let two = chi_main(
        "r.Route(\"/p\", func(r chi.Router) {\n\tx := r.With(a)\n\tx.Route(\"/s\", func(r chi.Router) { r.Get(\"/x\", h) })\n\t})
\tr.Route(\"/q\", func(r chi.Router) {\n\tx := r.With(a, b)\n\tx.Route(\"/s\", func(r chi.Router) { r.Get(\"/x\", h) })\n\t})",
    );
    check(&[(&[&two], &["GET /p/s/x", "GET /q/s/x"])]);
    let bases = chi_main(
        "r.Route(\"/p\", func(a chi.Router) {\n\tx := a.With(m)\n\tx.Route(\"/s\", users)\n\t})
\tr.Route(\"/q\", func(b chi.Router) {\n\tx := b.With(m)\n\tx.Route(\"/s\", users)\n\t})",
    );
    check(&[(&[&bases, users], &["GET /p/s/x", "GET /q/s/x"])]);
}

#[test]
fn with_of_something_that_is_no_router() {
    // In a file with a router `r`.
    for code in [
        "func f() { log.With(\"a\").Get(\"/x\", h) }",
        "func f() {\n\tx := log.With(\"a\")\n\tx.Get(\"/x\", h)\n}",
        "func f(r *Client) { r.With(1).Get(\"/x\", 1) }",
        "func f(r *Client) {\n\tr = r.WithContext(c)\n\tr.With(1).Get(\"/x\", 1)\n}",
        "func (r *Client) f() {\n\tx := r.With(1)\n\tx.Get(\"/x\", 1)\n}",
    ] {
        let code = format!("{}\n\n{code}", chi_main(""));
        check(&[(&[&code], &[])]);
    }
}

#[test]
fn router_with_middleware_is_mounted() {
    let users = "func users(r chi.Router) { r.Get(\"/x\", h) }";
    let on = |x: &str| format!("x := {x}.With(a)\n\tx.Route(\"/q\", users)\n\tx.Get(\"/z\", h)");
    for sub in ["chi.NewRouter()", "s"] {
        let own = format!("s := chi.NewRouter()\n\t{}", on(sub));
        let variable = chi_main(&format!("{own}\n\tr.Mount(\"/p\", x)"));
        check(&[(&[&variable, users], &["GET /p/q/x", "GET /p/z"])]);
        let function = format!("func api() http.Handler {{\n\t{own}\n\treturn x\n}}");
        let main = chi_main("r.Mount(\"/p\", api())");
        check(&[(&[&main, &function, users], &["GET /p/q/x", "GET /p/z"])]);
    }
    // The variable is not the router of the closure that it is used in.
    let outer = "x := r.With(a)\n\tr.Route(\"/p\", func(r chi.Router) {\n\tr.With(b).Get(\"/y\", h)\n\tx.Route(\"/s\", users)\n\t})";
    check(&[(&[&chi_main(outer), users], &["GET /p/y", "GET /s/x"])]);
}

#[test]
fn names_that_other_code_declares() {
    let users = "func users(r chi.Router) { r.Get(\"/x\", h) }";
    let in_p = |body: &str| {
        chi_main(&format!(
            "r.Route(\"/p\", func(r chi.Router) {{\n\t{body}\n\t}})"
        ))
    };
    for (main, expected) in [
        // The router of a block that is over.
        (
            in_p("if a {\n\tr := chi.NewRouter()\n\tr.Use(m)\n\t}\n\tr.Route(\"/s\", users)"),
            "GET /p/s/x",
        ),
        (
            chi_main(
                "s := chi.NewRouter()\n\tif a {\n\ts := log.With(1)\n\ts.Info()\n\t}\n\tr.Mount(\"/a\", s)\n\ts.Route(\"/s\", users)",
            ),
            "GET /a/s/x",
        ),
        (
            in_p("x := r.With(a)\n\tif a {\n\tx := s\n\tusers(x)\n\t}"),
            "GET /x",
        ),
        (
            in_p("x := r.With(a)\n\tfor _, x := range subs {\n\tusers(x)\n\t}"),
            "GET /x",
        ),
        // Two values.
        (
            chi_main(
                "x := r.With(a)\n\tif a {\n\tx = chi.NewRouter()\n\t}\n\tx.Route(\"/s\", users)\n\tr.Mount(\"/a\", x)",
            ),
            "GET /a/s/x",
        ),
        (in_p("r := chi.NewRouter().With(a)\n\tusers(r)"), "GET /x"),
        // A function `With` of another package.
        (
            chi_main("x := shop.With(r, a)\n\tx.Route(\"/s\", users)\n\tr.Mount(\"/a\", x)"),
            "GET /a/s/x",
        ),
    ] {
        check(&[(&[&main, users], &[expected])]);
    }
    // Set later: not followed, as before.
    let later =
        chi_main("s := chi.NewRouter()\n\tvar x chi.Router\n\tx = s.With(a)\n\tx.Get(\"/x\", h)");
    check(&[(&[&later], &[])]);
    let client = format!(
        "{}\n\nfunc f() {{\n\tctx, r := client()\n\tr.With(1).Get(\"/x\", ctx)\n}}",
        chi_main("")
    );
    check(&[(&[&client], &[])]);
    for code in [
        // A parameter with another value, that of a closure with an unknown prefix.
        "func f(r chi.Router) {\n\tr = r.With(a)\n\tr.With(b).Get(\"/x\", h)\n}",
        "func f(r chi.Router) { r.Route(cfg.Base, func(r chi.Router) { r.With(b).Get(\"/x\", h) }) }",
        "func f() {\n\tvar r chi.Router = chi.NewRouter()\n\tr.With(b).Get(\"/x\", h)\n}",
    ] {
        check(&[(&[code], &["GET /x"])]);
    }
}
