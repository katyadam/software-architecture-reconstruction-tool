//! The type of the object of a call is that of the innermost declaration (#219).

use java_extractor::extraction::extract_syntactic;

/// The type of `r` in the call `r.go()` of a file.
fn type_of_r(code: &str) -> Option<String> {
    let record = extract_syntactic(code, "S.java").unwrap();
    let mut calls = record.call_statements.into_iter().map(|c| c.metadata);
    let call = calls.find(|c| c.function_name.ends_with("r.go()")).unwrap();
    call.invoked_on
}

#[test]
fn every_declaration_counts() {
    for code in [
        "class S { void m(R r) { r.go(); } }",
        "class S { void m(@Q(\"x\") final R r) { r.go(); } }",
        "class S { S(R r) { r.go(); } }",
        "class S { F f = (R r) -> r.go(); }",
        "class S { void m() { R r = null; r.go(); } }",
        "class S { void m() { var r = new R(); r.go(); } }",
        "class S { void m(R q) { var r = q; r.go(); } }",
        "class S { void m(List<R> l) { for (R r : l) r.go(); } }",
        "class S { void m() { try (R r = x()) { r.go(); } } }",
        "class S { void m() { r.go(); } O q, p; R r; }",
        "class S { R r; void m() { this.r.go(); } }",
        "class S { static R r; void m() { S.r.go(); } }",
        "record S(int a) { static R r = new R(); void m() { r.go(); } }",
        "record S(R r) { void m() { r.go(); } }",
        "record S(R r) { void m() { this.r.go(); } }",
        "enum S { A; static R r; void m() { r.go(); } }",
        "interface S { R r = null; default void m() { r.go(); } }",
        "class S { R r; class I { void m() { r.go(); } } }",
    ] {
        assert_eq!(type_of_r(code).as_deref(), Some("R"), "{code}");
    }
}

#[test]
fn inner_declaration_hides_outer_one() {
    for code in [
        "class S { O r; void m(R r) { r.go(); } }",
        "class S { O r; void m() { { R r = null; r.go(); } } }",
        "class S { R r; void m() { { O r = null; } r.go(); } }",
        "class S { R r; void m(O r) { this.r.go(); } }",
        "class S { R r; void o(O r) { } void m() { r.go(); } }",
        "class S { R r; void m() { for (O r : r.go()) { } } }",
        "class S { R r; void m() { try (O r = x()) { } finally { r.go(); } } }",
        "class S { R r; void m() { try (O r = x()) { } catch (E e) { r.go(); } } }",
        "class S { O r; Object m() { return new Object() { R r; void n() { r.go(); } }; } }",
    ] {
        assert_eq!(type_of_r(code).as_deref(), Some("R"), "{code}");
    }
    for code in [
        "class S { R r; void m(O r) { r.go(); } }",
        "class S { R r; class I { O r; void m() { r.go(); } } }",
    ] {
        assert_eq!(type_of_r(code).as_deref(), Some("O"), "{code}");
    }
}

/// Then the lookup of pass 2 decides.
#[test]
fn unknown_declaration_tells_nothing() {
    for code in [
        "class S { R r; F f = r -> r.go(); }",
        "class S { R r; F f = (a, r) -> r.go(); }",
        "class S { R r; void m(List<R> l) { for (var r : l) r.go(); } }",
        "class S { R r; void m() { var r = x(); r.go(); } }",
        // A field of `B` may hide the outer one.
        "class S { R r; class I extends B { void m() { r.go(); } } }",
        "class S { void m() { r.go(); } }",
        "record S(R r) { void m() { try { } catch (E r) { r.go(); } } }",
        "class S { R r; class I { void m() { if (o instanceof E r) r.go(); } } }",
        "class S { R r; class I { void m() { if (!(o instanceof E r)) return; r.go(); } } }",
        "class S { R r; class I { void m() { switch (o) { case E r -> r.go(); } } } }",
        "class S { R r; class I { void m() { switch (o) { case E r: r.go(); } } } }",
        "class S { R r; class I { void m() { switch (o) { case P(E r) -> r.go(); } } } }",
    ] {
        assert_eq!(type_of_r(code), None, "{code}");
    }
}

#[test]
fn scopes_of_switch_cases() {
    let own = "class S { O r; void m() { switch (c) { case 1: R r; break; case 2: r.go(); } } }";
    assert_eq!(type_of_r(own).as_deref(), Some("R"));
    let behind = "class S { O r; void m() { switch (c) { case 1: R r; } r.go(); } }";
    assert_eq!(type_of_r(behind).as_deref(), Some("O"));
    let arrow = "class S { O r; void m() { switch (c) { case 1 -> { R r; } case 2 -> r.go(); } } }";
    assert_eq!(type_of_r(arrow).as_deref(), Some("O"));
}

#[test]
fn only_a_web_client_chain_has_the_type_of_its_start() {
    let types = |code: &str| {
        let record = extract_syntactic(code, "S.java").unwrap();
        let calls = record.call_statements.into_iter().map(|c| c.metadata);
        let mut types: Vec<_> = calls.map(|c| (c.function_name, c.invoked_on)).collect();
        types.sort();
        types
    };
    let some = |name: &str, datatype: Option<&str>| (name.into(), datatype.map(str::to_string));
    assert_eq!(
        types("class S { void m(R r) { r.get().uri(u); } }"),
        [
            some("r.get()", Some("R")),
            some("r.get().uri(u)", Some("R"))
        ]
    );
    assert_eq!(
        types("class S { R r; void m() { this.r.get(u).put(v); } }"),
        [
            some("this.r.get(u)", Some("R")),
            some("this.r.get(u).put(v)", None)
        ]
    );
}
