use models::ir::ast::Expr;
use statix::{
    java::matcher::JavaCallableMatcher,
    parse_java, symbolic_evaluation,
    util::{get_java_tree, load_file},
};

// ── Existing test ─────────────────────────────────────────────────────────────

#[test]
fn should_return_correct_variable_with_value_and_datatype() {
    let file_name = "./examples/RestCallAfterMethodInvocation.java".to_string();
    let code = load_file(&file_name).unwrap();
    let tree = get_java_tree(&code);
    let methods_map = parse_java(&tree, &code);

    let result = symbolic_evaluation(
        &methods_map,
        "boolean drawbackMoney(String,String,HttpHeaders)",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("This test should not fail!");
    assert_eq!(
        result.return_value,
        Expr::Empty,
        "Return expression should be empty, the method returns void"
    );
    let looked_variable = result
        .final_env
        .get("inside_payment_service_url")
        .expect("inside_payment_service_url should be in the final env!");
    assert_eq!(
        looked_variable.0,
        Some("String".to_string()),
        "inside_payment_service_url should have datatype String"
    );
    assert_eq!(
        looked_variable.1,
        Expr::Literal("http://ts-inside-payment-service aa".to_string()),
        "inside_payment_service_url should have correct value"
    )
}

// ── Parser: literal propagation ───────────────────────────────────────────────

#[test]
fn java_string_literal_declaration_and_return() {
    let code = r#"
class Svc {
    String getUrl() {
        String url = "http://example.com";
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("http://example.com".to_string()),
        "string literal should propagate through variable declaration to return site"
    );
}

#[test]
fn java_integer_literal_declaration_and_return() {
    let code = r#"
class Svc {
    int getPort() {
        int port = 8080;
        return port;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(&map, "int getPort()", Box::new(JavaCallableMatcher::new()))
        .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("8080".to_string()),
        "integer literal should propagate as its string representation"
    );
}

// ── Parser: string concatenation and constant folding ────────────────────────

#[test]
fn java_string_concatenation_folds_to_literal() {
    let code = r#"
class Svc {
    String buildUrl() {
        String base = "http://svc";
        String path = "/api/v1";
        String url = base + path;
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String buildUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("http://svc/api/v1".to_string()),
        "two String literals connected by + should be constant-folded into one Literal"
    );
}

#[test]
fn java_concat_with_param_produces_concat_expr() {
    let code = r#"
class Svc {
    String buildUrl(String host) {
        String path = "/orders";
        String url = host + path;
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String buildUrl(String)",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    if let Expr::Concat(lhs, rhs) = &result.return_value {
        assert_eq!(
            **lhs,
            Expr::Var("host".to_string()),
            "left side should be the unresolved param variable"
        );
        assert_eq!(
            **rhs,
            Expr::Literal("/orders".to_string()),
            "right side should be the resolved path literal"
        );
    } else {
        panic!("Expected Expr::Concat, got {:?}", result.return_value);
    }
}

#[test]
fn java_deeply_nested_concat_folds_to_single_literal() {
    let code = r#"
class Svc {
    String buildUrl() {
        String a = "http://";
        String b = "host";
        String c = "/path";
        String ab = a + b;
        String url = ab + c;
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String buildUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("http://host/path".to_string()),
        "multi-step constant folding: a+b then (a+b)+c should produce one Literal"
    );
}

// ── Evaluator: branch selection with boolean literals ────────────────────────

/// Java `true` becomes Expr::Literal("true"). The join function checks for the
/// lowercase "true" string, so Java true DOES trigger deterministic then-branch
/// selection. This contrasts with Python's `True` which does not.
#[test]
fn java_boolean_true_selects_then_branch() {
    let code = r#"
class Svc {
    String getEnv() {
        boolean isProd = true;
        String env = "";
        if (isProd) {
            env = "production";
        } else {
            env = "development";
        }
        return env;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getEnv()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("production".to_string()),
        "literal `true` condition should deterministically select the then-branch"
    );
}

#[test]
fn java_boolean_false_selects_else_branch() {
    let code = r#"
class Svc {
    String getEnv() {
        boolean isProd = false;
        String env = "";
        if (isProd) {
            env = "production";
        } else {
            env = "development";
        }
        return env;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getEnv()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("development".to_string()),
        "literal `false` condition should deterministically select the else-branch"
    );
}

#[test]
fn java_unknown_condition_joins_branches() {
    let code = r#"
class Svc {
    String getUrl(boolean useProd) {
        String url = "";
        if (useProd) {
            url = "http://prod";
        } else {
            url = "http://dev";
        }
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl(boolean)",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    if let Expr::Joined { vals } = &result.return_value {
        assert!(
            vals.contains(&Expr::Literal("http://prod".to_string())),
            "then-branch value should be in Joined"
        );
        assert!(
            vals.contains(&Expr::Literal("http://dev".to_string())),
            "else-branch value should be in Joined"
        );
        assert!(
            !vals.contains(&Expr::Literal(String::new())),
            "pre-if original value should NOT appear — both branches overwrite it"
        );
    } else {
        panic!(
            "Expected Expr::Joined for unknown boolean param condition, got {:?}",
            result.return_value
        );
    }
}

#[test]
fn java_if_with_no_else_and_false_condition_keeps_original_value() {
    let code = r#"
class Svc {
    String getUrl() {
        String url = "http://default";
        boolean flag = false;
        if (flag) {
            url = "http://override";
        }
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("http://default".to_string()),
        "false condition with no else: then-branch skipped, original value preserved"
    );
}

// ── Evaluator: cross-method call resolution ───────────────────────────────────

#[test]
fn java_zero_param_callee_is_resolved_cross_method() {
    let code = r#"
class Svc {
    String getBase() {
        return "http://base-service";
    }
    String getFullUrl() {
        String url = getBase();
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getFullUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("http://base-service".to_string()),
        "zero-param callee should be resolved and its return literal inlined"
    );
}

#[test]
fn java_method_invocation_with_literal_arg_folds() {
    let code = r#"
class Svc {
    String getServiceUrl(String name) {
        return "http://" + name;
    }
    String buildUrl() {
        String serviceName = "my-service";
        String url = getServiceUrl(serviceName);
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String buildUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("http://my-service".to_string()),
        "literal argument passed to a callee should participate in constant folding"
    );
}

#[test]
fn java_unknown_method_invocation_produces_empty() {
    let code = r#"
class Svc {
    String getUrl() {
        String url = unknownMethod();
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("unknown method should not cause an error");

    assert_eq!(
        result.return_value,
        Expr::Empty,
        "call to an unknown method should produce Expr::Empty, not an error"
    );
}

// ── Parser: expression edge cases ────────────────────────────────────────────

#[test]
fn java_parenthesized_expression_is_transparent() {
    let code = r#"
class Svc {
    String getUrl() {
        String url = ("http://svc");
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("http://svc".to_string()),
        "parenthesized expression should be transparent — same as unparenthesized literal"
    );
}

#[test]
fn java_non_plus_binary_operator_produces_empty() {
    let code = r#"
class Svc {
    int compute() {
        int x = 10;
        int y = x * 2;
        return y;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(&map, "int compute()", Box::new(JavaCallableMatcher::new()))
        .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Empty,
        "non-+ binary operators are not supported and should yield Expr::Empty"
    );
}

// ── Parser: key format ────────────────────────────────────────────────────────

#[test]
fn java_parse_produces_correct_header_key() {
    let code = r#"
class Svc {
    String getUrl() {
        return "http://svc";
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);

    assert!(
        map.contains_key("String getUrl()"),
        "Java method header key should follow format 'ReturnType methodName(TypeList)', map keys: {:?}",
        map.keys().collect::<Vec<_>>()
    );
}

#[test]
fn java_parse_header_key_with_typed_params() {
    let code = r#"
class Svc {
    String buildUrl(String host, int port) {
        return host;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);

    assert!(
        map.contains_key("String buildUrl(String,int)"),
        "param types (without param names) should appear in mangled header key, map keys: {:?}",
        map.keys().collect::<Vec<_>>()
    );
}

// ── Evaluator: try/catch ──────────────────────────────────────────────────────

#[test]
fn java_try_catch_joins_both_branches() {
    let code = r#"
class Svc {
    String getUrl() {
        String url;
        try {
            url = "http://service";
        } catch (Exception e) {
            url = "http://fallback";
        }
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    // try/catch is modelled as if with unknown condition, so both branches are joined
    if let Expr::Joined { vals } = &result.return_value {
        assert!(
            vals.contains(&Expr::Literal("http://service".to_string())),
            "try-branch value should be in Joined"
        );
        assert!(
            vals.contains(&Expr::Literal("http://fallback".to_string())),
            "catch-branch value should be in Joined"
        );
    } else {
        panic!(
            "Expected Expr::Joined for try/catch with differing branches, got {:?}",
            result.return_value
        );
    }
}

// ── Receiver: method call evaluation ─────────────────────────────────────────

#[test]
fn java_unknown_method_on_literal_receiver_returns_receiver() {
    let code = r#"
class Svc {
    String getUrl() {
        String base = "http://svc";
        String trimmed = base.trim();
        return trimmed;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("http://svc".to_string()),
        "unknown method on a resolved receiver should return the receiver value"
    );
}

#[test]
fn java_unknown_method_on_unresolvable_receiver_produces_empty() {
    let code = r#"
class Svc {
    String getUrl() {
        String url = SomeLib.create();
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("unknown method on unresolvable receiver should not crash");

    assert_eq!(
        result.return_value,
        Expr::Empty,
        "method call on an unresolvable receiver should yield Expr::Empty"
    );
}

#[test]
fn java_known_method_called_via_receiver_resolves_normally() {
    let code = r#"
class Svc {
    String getBase() {
        return "http://base-service";
    }
    String getUrl(Svc svc) {
        String url = svc.getBase();
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl(Svc)",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("evaluation should succeed");

    assert_eq!(
        result.return_value,
        Expr::Literal("http://base-service".to_string()),
        "known method on receiver should be resolved via cross-method evaluation"
    );
}

// ── Evaluator: error and empty-body cases ─────────────────────────────────────

#[test]
fn java_empty_method_body_returns_empty() {
    let code = r#"
class Svc {
    String getUrl() {
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("empty body should not panic");

    assert_eq!(
        result.return_value,
        Expr::Empty,
        "method with no statements should yield Expr::Empty"
    );
}

#[test]
fn java_nonexistent_callable_returns_eval_error() {
    let code = r#"
class Svc {
    String getUrl() {
        return "http://svc";
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String doesNotExist()",
        Box::new(JavaCallableMatcher::new()),
    );

    assert!(
        result.is_err(),
        "requesting evaluation of a non-existent callable should return Err"
    );
}

#[test]
fn java_assignment_to_a_field_keeps_the_rest_of_the_method() {
    let code = r#"
class Svc {
    String getUrl() {
        String url = "http://svc";
        last = url;
        return url;
    }
}
"#;
    let tree = get_java_tree(code);
    let map = parse_java(&tree, code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("a field assignment should not fail the method");

    assert_eq!(result.return_value, Expr::Literal("http://svc".into()));
    assert!(!result.final_env.contains_key("last"));
}

#[test]
fn comments_do_not_replace_a_value() {
    let code = r#"
class Svc {
    String getUrl() {
        String url = (/* host */ "http://svc");
        return /* the base */ url;
    }
}
"#;
    let map = parse_java(&get_java_tree(code), code);
    let result = symbolic_evaluation(
        &map,
        "String getUrl()",
        Box::new(JavaCallableMatcher::new()),
    )
    .expect("a comment should not fail the method");

    assert_eq!(result.return_value, Expr::Literal("http://svc".into()));
}

#[test]
fn constructor_is_a_callable_with_its_own_locals() {
    let code = r#"
class Svc {
    Svc(String path) {
        super();
        String url = "http://svc" + "/items";
    }
}
"#;
    let map = parse_java(&get_java_tree(code), code);
    let result = symbolic_evaluation(&map, "Svc(String)", Box::new(JavaCallableMatcher::new()))
        .expect("a constructor is a callable");

    assert!(map["Svc(String)"].metadata.is_constructor);
    assert_eq!(
        result.final_env["url"].1,
        Expr::Literal("http://svc/items".into())
    );
}

// ── Evaluator: values after branches and of helpers (#265, #268, #269) ────────

/// The values that `caller` returns.
fn returned(methods: &str) -> Vec<String> {
    let code = format!("class Svc {{ {methods} }}");
    let map = parse_java(&get_java_tree(&code), &code);
    let matcher = Box::new(JavaCallableMatcher::new());
    let result = symbolic_evaluation(&map, "String caller(int)", matcher).expect("should succeed");
    statix::expr::literals(&[result.return_value])
}

#[test]
fn java_equal_values_of_all_branches_replace_the_old_one() {
    for branches in [
        r#"if (n > 0) { u = "new"; } else { u = "new"; }"#,
        r#"try { u = "new"; } catch (Exception e) { u = "new"; }"#,
        r#"switch (n) { case 1: u = "new"; break; default: u = "new"; }"#,
    ] {
        let code = format!(r#"String caller(int n) {{ String u = "old"; {branches} return u; }}"#);
        assert_eq!(returned(&code), ["new"], "{code}");
    }
}

#[test]
fn java_helper_drops_the_values_of_paths_that_ended() {
    for (body, expected) in [
        (
            r#"if (n > 0) { if (n > 1) { u = "x"; throw new E(u); } log(u); } return u;"#,
            vec!["a"],
        ),
        (
            r#"if (n > 0) { u = "x"; return null; } return u;"#,
            vec!["a"],
        ),
        (
            r#"try { u = "b"; } catch (E e) { return null; } return u;"#,
            vec!["b"],
        ),
        (r#"if (n > 0) { return u; } return null;"#, vec!["a"]),
        (r#"if (n > 0) { return u; } return "b";"#, vec!["a", "b"]),
    ] {
        let code = format!(
            r#"String helper(int n) {{ String u = "a"; {body} }} String caller(int n) {{ return helper(n); }}"#
        );
        assert_eq!(returned(&code), expected, "{code}");
    }
}
