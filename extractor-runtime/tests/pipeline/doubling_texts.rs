//! Texts that double with each line are unknown, and the normal URL beside them stays known.

use crate::pipeline::call_site_values::targets;

/// A target can still have many parts without a value.
const MAX_TARGET: usize = 100_000;

fn assert_ends(path: &str, code: &str) {
    let got = targets(path, code);
    assert!(got.iter().any(|t| t == "http://b/ok"), "{code}: {got:?}");
    assert!(got.iter().all(|t| t.len() < MAX_TARGET), "{code}");
}

/// `line` 40 times, with `$a` and `$b` as the variables before and after it.
fn chain(line: &str) -> String {
    let line = |i: usize| {
        line.replace("$a", &format!("x{i}"))
            .replace("$b", &format!("x{}", i + 1))
    };
    (0..40).map(line).collect()
}

#[test]
fn java() {
    for (line, last) in [
        ("String $b = $a + $a;", "x40"),
        ("x0 += x0;", "x0"),
        ("for (String s : xs) { x0 = x0 + x0; }", "x0"),
        (r#"String $b = String.format("%s%s", $a, $a);"#, "x40"),
        ("String $b = twice($a);", "x40"),
    ] {
        for start in ["p", "\"a\""] {
            let body = chain(line);
            assert_ends(
                "svc/C.java",
                &format!(
                    "class C {{ RestTemplate rest; String twice(String t) {{ return t + t; }} \
                     void go(String p) {{ String x0 = {start}; {body} \
                     rest.delete(\"http://b/\" + {last}); rest.delete(\"http://b/ok\"); }} }}"
                ),
            );
        }
    }
}

#[test]
fn python() {
    for (line, last) in [
        ("    $b = $a + $a\n", "x40"),
        ("    x0 += x0\n", "x0"),
        ("    $b = f\"{$a}{$a}\"\n", "x40"),
        ("    $b = \"{}{}\".format($a, $a)\n", "x40"),
        ("    $b = \"%s%s\" % ($a, $a)\n", "x40"),
        ("    $b = $a.replace(\"a\", \"aa\")\n", "x40"),
        ("    $b = twice($a)\n", "x40"),
    ] {
        for start in ["p", "\"a\""] {
            let body = chain(line);
            assert_ends(
                "svc/m.py",
                &format!(
                    "import requests\ndef twice(t):\n    return t + t\ndef go(p):\n    x0 = {start}\n{body}    \
                     requests.get(\"http://b/\" + {last})\n    requests.get(\"http://b/ok\")\n"
                ),
            );
        }
    }
}

#[test]
fn go() {
    let helpers: String = (0..40)
        .map(|i| {
            format!(
                "func h{}(t string) string {{ return h{i}(t) + h{i}(t) }}\n",
                i + 1
            )
        })
        .collect();
    for (line, last) in [
        ("\t$b := $a + $a\n", "x40"),
        ("\t$b := fmt.Sprintf(\"%s%s\", $a, $a)\n", "x40"),
        ("\t$b := h0($a)\n", "x40"),
        ("", "h40(x0)"),
    ] {
        for start in ["p", "\"a\""] {
            let body = chain(line);
            assert_ends(
                "svc/m.go",
                &format!(
                    "package main\nimport \"net/http\"\nfunc h0(t string) string {{ return t + t }}\n{helpers}\
                     func Go(p string) {{\n\tx0 := {start}\n{body}\thttp.Get(\"http://b/\" + {last})\n\t\
                     http.Get(\"http://b/ok\")\n}}\n"
                ),
            );
        }
    }
}
