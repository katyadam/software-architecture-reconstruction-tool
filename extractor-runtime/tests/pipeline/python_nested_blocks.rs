//! Python URLs in variables bound inside loops, `match`, `finally` and `else` (#249).

use crate::pipeline::call_site_values::{destinations, targets};

const A: &str = "http://a/i";
const B: &str = "http://b/i";

/// Sorted targets of the calls in a function with the statements `body`: `GET` calls `url`,
/// `A` and `B` are URLs.
fn targets_of(body: &str) -> Vec<String> {
    let body = body
        .replace("GET", "requests.get(url)")
        .replace("\"A\"", &format!("\"{A}\""))
        .replace("\"B\"", &format!("\"{B}\""));
    let code = format!(
        "import requests\nBASE = \"http://a\"\nTAKEN = \"{A}\"\n\nasync def load(n, xs):\n{body}"
    );
    let mut got = targets("svc/client.py", &code);
    got.sort();
    got.dedup();
    got
}

fn assert_targets(cases: &[(&str, &[&str])]) {
    for (body, expected) in cases {
        assert_eq!(targets_of(body), *expected, "{body}");
    }
}

const BLOCKS: &[&str] = &[
    " for x in xs:\n  $",
    " async for x in xs:\n  $",
    " while n:\n  $",
    " while True:\n  if n:\n   break\n  $",
    " for x in xs:\n  pass\n else:\n  $",
    " while n:\n  pass\n else:\n  $",
    " match n:\n  case 1:\n   $",
    " match n:\n  case [x, *_] if x:\n   $",
    " try:\n  n()\n finally:\n  $",
    " try:\n  n()\n except ValueError:\n  pass\n else:\n  $",
];

#[test]
fn a_url_bound_in_a_block_has_its_value() {
    for block in BLOCKS {
        let inside = block.replace('$', "url = \"A\"; GET\n");
        assert_eq!(targets_of(&inside), [A], "{inside}");
        let after = block.replace('$', "url = \"A\"\n") + " GET\n";
        assert_eq!(targets_of(&after), [A], "{after}");
    }
}

#[test]
fn an_unknown_name_in_a_block_costs_only_its_statement() {
    for block in BLOCKS {
        for unknown in ["y = MISSING", "y = MISSING + \"/x\"", "return MISSING"] {
            let block = block.replace('$', &format!("{unknown}\n"));
            let body = format!(" url = \"A\"\n{block} GET\n");
            assert_eq!(targets_of(&body), [A], "{body}");
        }
    }
}

#[test]
fn loops_keep_the_values_of_every_run() {
    assert_targets(&[
        (
            " url = \"A\"\n for x in xs:\n  url = \"B\"\n GET\n",
            &[A, B],
        ),
        (" url = \"A\"\n while url:\n  GET\n  url = \"B\"\n", &[A, B]),
        (" url = \"A\"\n for x in xs:\n  url = \"B\"\n  GET\n", &[B]),
        (
            " for x in xs:\n  if x:\n   url = \"A\"\n   break\n  url = \"B\"\n GET\n",
            &[A, B],
        ),
        // The inner `else` goes on with the outer loop.
        (
            " for x in xs:\n  url = \"A\"\n  for y in x:\n   pass\n  else:\n   continue\n  url = \"B\"\n GET\n",
            &[A, B],
        ),
        // The next page is unknown, the first one is not.
        (
            " url = f\"{BASE}/i\"\n while url:\n  r = GET\n  url = r.json()[\"next\"]\n",
            &[A],
        ),
        (
            " i = 0\n while n:\n  url = f\"http://a/{i}\"\n  GET\n  i = i + 1\n",
            &["http://a/{i}"],
        ),
    ]);
}

#[test]
fn paths_that_leave_the_loop_do_not_lead_on() {
    assert_targets(&[
        (
            " for x in xs:\n  url = \"A\"\n  if x:\n   url = \"B\"\n   continue\n  GET\n",
            &[A],
        ),
        (
            " for x in xs:\n  try:\n   url = \"A\"\n  except KeyError:\n   url = \"B\"\n   continue\n  GET\n",
            &[A],
        ),
        (
            " url = \"A\"\n for x in xs:\n  if x:\n   url = \"B\"\n   break\n else:\n  GET\n",
            &[A],
        ),
        (
            " url = \"A\"\n for x in xs:\n  if x:\n   url = \"B\"\n   break\n GET\n",
            &[A, B],
        ),
        (" for url in [\"A\", \"B\"]:\n  print(url)\n GET\n", &[B]),
        (
            " for url in [\"A\", \"B\"]:\n  if n(url):\n   break\n GET\n",
            &[A, B],
        ),
    ]);
}

#[test]
fn an_old_value_stays_possible() {
    assert_targets(&[
        (
            " url = \"A\"\n for x in xs:\n  url = str(url)\n  GET\n",
            &[A],
        ),
        (
            " url = \"A\"\n for x in xs:\n  url = url or x\n  GET\n",
            &[A],
        ),
        (
            " url = \"A\"\n try:\n  n()\n except KeyError:\n  pass\n else:\n  url = \"B\"\n GET\n",
            &[A, B],
        ),
        (
            " url = \"A\"\n try:\n  n()\n except KeyError:\n  pass\n else:\n  url = \"B\"\n  return\n GET\n",
            &[A],
        ),
        (
            " h = \"a\"\n url = f\"http://{h}/i\"\n if n:\n  url = \"B\"\n h = \"c\"\n GET\n",
            &[A, B],
        ),
    ]);
}

#[test]
fn a_text_built_from_several_values_has_all_of_them() {
    assert_targets(&[
        (
            " h = \"http://a\"\n while n:\n  h = n()\n url = h + \"/i\"\n GET\n",
            &[A],
        ),
        (
            " h = \"http://a\"\n while n:\n  h = \"http://b\"\n url = h + \"/i\"\n GET\n",
            &[A, B],
        ),
        (
            " h = \"http://a\"\n for x in xs:\n  url = h + \"/i\"\n  GET\n  h = x\n",
            &[A],
        ),
    ]);
}

/// Each branch copies all values so far.
#[test]
fn many_branches_of_a_loop_do_not_explode() {
    let mut body = " while True:\n".to_string();
    for k in 0..100 {
        body +=
            &format!("  if n == {k}:\n   url = \"http://h{k}/i\"\n   u{k} = url\n   continue\n");
    }
    assert_eq!(targets_of(&(body + "  GET\n")).len(), 100);
}

#[test]
fn a_loop_target_hides_the_outer_name() {
    assert_targets(&[
        (" url = \"A\"\n for url in xs:\n  GET\n", &["url"]),
        (" url = \"A\"\n for n, (url, x) in xs:\n  GET\n", &["url"]),
        (" for TAKEN in xs:\n  requests.get(TAKEN)\n", &["TAKEN"]),
        (" for url in [\"A\", \"B\", n]:\n  GET\n", &[A, B]),
        (
            " for h in (\"a\", \"b\"):\n  requests.get(f\"http://{h}/i\")\n",
            &[A, B],
        ),
    ]);
}

#[test]
fn cases_are_alternatives() {
    let body = |last: &str| {
        format!(
            " url = \"http://c/i\"\n match n:\n  case 1:\n   url = \"A\"\n  case {last}:\n   url = \"B\"\n GET\n"
        )
    };
    for last in ["_", "other"] {
        assert_eq!(targets_of(&body(last)), [A, B], "{last}");
    }
    for last in ["2", "Color.RED", "other if other", "a, b", "[_]", "None"] {
        assert_eq!(targets_of(&body(last)), [A, B, "http://c/i"], "{last}");
    }
}

#[test]
fn a_pattern_hides_only_the_names_it_binds() {
    for (pattern, expected) in [
        ("url", "url"),
        ("{\"k\": url}", "url"),
        ("{**url}", "url"),
        ("[_, *url]", "url"),
        ("str() as url", "url"),
        ("Point(x=url)", "url"),
        ("Point(url)", "url"),
        ("Point(url=1)", A),
        ("Color.url", A),
        ("url.RED", A),
        ("url()", A),
    ] {
        let body = format!(" url = \"A\"\n match n:\n  case {pattern}:\n   GET\n");
        assert_eq!(targets_of(&body), [expected], "{pattern}");
    }
}

#[test]
fn a_guard_sees_what_its_pattern_binds() {
    let body = " url = \"A\"\n match n:\n  case {\"u\": url} if GET:\n   pass\n";
    assert_eq!(targets_of(body), ["url"]);
}

/// Each text keeps the `h` that it was made with.
#[test]
fn values_of_branches_are_not_combined() {
    let body = " if n:\n  h = \"a\"\n  url = f\"http://{h}/i\"\n else:\n  h = \"b\"\n  url = f\"http://{h}/j\"\n GET\n";
    assert_eq!(targets_of(body), ["http://a/i", "http://b/j"]);
}

#[test]
fn finally_always_runs_and_handlers_do_not_see_the_else() {
    assert_targets(&[
        (
            " try:\n  url = \"A\"\n finally:\n  url = \"B\"\n GET\n",
            &[B],
        ),
        (
            " url = \"A\"\n try:\n  return n()\n finally:\n  GET\n",
            &[A],
        ),
        (
            " url = \"A\"\n try:\n  n()\n except ValueError:\n  GET\n else:\n  url = \"B\"\n",
            &[A],
        ),
        (
            " try:\n  url = \"A\"\n except ValueError:\n  url = \"B\"\n else:\n  GET\n",
            &[A],
        ),
    ]);
}

#[test]
fn module_constants_survive_blocks() {
    let block = |code: &str| {
        let code = format!("import requests\n{code}\n\ndef load():\n requests.get(URL)\n");
        targets("svc/client.py", &code)
    };
    let url = format!("URL = \"{A}\"");
    for code in [
        format!("for x in range(3):\n {url}"),
        format!("{url}\nfor x in range(3):\n y = MISSING"),
        format!("try:\n x = 1\nfinally:\n {url}"),
        format!("try:\n x = 1\nexcept ValueError:\n pass\nelse:\n y = MISSING\n {url}"),
        format!("{url}\nif MISSING:\n y = 1"),
        format!("{url}\nfor x in range(3):\n if x:\n  URL = \"{B}\""),
    ] {
        assert_eq!(block(&code), [A], "{code}");
    }
}

/// The topics of the producers in a function with the statements `body`; `None`: not known.
fn topics(body: &str) -> Vec<Option<String>> {
    let code = format!(
        "from kafka import KafkaProducer\n\nproducer = KafkaProducer()\n\ndef load(v, xs):\n{body}"
    );
    let edges = destinations("svc/client.py", &code).into_iter();
    edges
        .map(|(_, topic, unresolved)| topic.filter(|_| !unresolved))
        .collect()
}

#[test]
fn topics_of_loops_are_sure() {
    let orders = Some("orders".to_string());
    let bound = " for x in xs:\n  t = \"orders\"\n  producer.send(t, v)\n";
    assert_eq!(topics(bound), [orders]);
    for next in [
        "t += \"s\"",
        "t = t + \"s\"",
        "t = x",
        "t = f\"{t}s\"",
        "u = t = x",
        "t, v.u = x",
    ] {
        let body = format!(" t = \"orders\"\n for x in xs:\n  producer.send(t, v)\n  {next}\n");
        assert_eq!(topics(&body), [None], "{next}");
    }
    for block in BLOCKS {
        let after = |change: &str| {
            let block = block.replace('$', &format!("{change}\n"));
            topics(&format!(" t = \"orders\"\n{block} producer.send(t, v)\n"))
        };
        assert_eq!(after("t += v.name"), [None], "{block}");
        assert_eq!(after("t += \"s\""), after("t = t + \"s\""), "{block}");
    }
    for kept in ["ids = [t for t in xs]", "xs.sort(key=lambda t: t.id)"] {
        let body = format!(" t = \"orders\"\n {kept}\n producer.send(t, v)\n");
        assert_eq!(topics(&body), [Some("orders".to_string())], "{kept}");
    }
    for change in ["i += 1\n  t = \"a\" + str(i)", "t, u = u, \"c\""] {
        let body =
            format!(" t = \"a\"\n i = u = 0\n while v:\n  producer.send(t, v)\n  {change}\n");
        assert_eq!(topics(&body), [None], "{change}");
    }
    let shifted =
        " t = \"a\"\n u = \"b\"\n while v:\n  producer.send(t, v)\n  t = u\n  u = \"c\"\n";
    assert_eq!(topics(shifted), [None]);
}
