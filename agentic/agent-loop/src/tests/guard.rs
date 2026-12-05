//! Answer guard: forced evidence call, hash, and the cases that force nothing.

use std::collections::BTreeSet;

use super::*;

/// Needs `tools` for the answer `svc-b` only.
struct Needs(&'static [&'static str]);

impl Guard<String> for Needs {
    fn id(&self) -> &str {
        "needs"
    }

    fn evidence(&self, answer: &String) -> Option<&[&str]> {
        (answer == "svc-b").then_some(self.0)
    }
}

/// One option per listed id; the tool is the id up to `:`.
struct Mixed(Vec<&'static str>);

impl Tools for Mixed {
    fn available(&self, taken: &BTreeSet<String>) -> Vec<ToolOption> {
        self.0
            .iter()
            .filter(|id| !taken.contains(**id))
            .map(|id| {
                let (tool, args) = id.split_once(':').unwrap_or((id, ""));
                ToolOption {
                    id: id.to_string(),
                    tool: tool.into(),
                    args: args.into(),
                    description: id.to_string(),
                }
            })
            .collect()
    }

    fn run(&self, option: &ToolOption) -> String {
        format!("output of {}", option.id)
    }
}

fn mixed() -> Mixed {
    Mixed(vec![
        "callers:f",
        "open:a.py#db",
        "receiver:x",
        "service:own",
    ])
}

async fn guarded(
    name: &str,
    model: &mut Scripted,
    tools: &Mixed,
    budget: usize,
    needs: &'static [&'static str],
) -> Session<String> {
    let log = Log::open(&temp_log(name)).expect("open log");
    let guard = Needs(needs);
    run_guarded_session(&key("P"), "task", model, tools, budget, Some(&guard), &log)
        .await
        .expect("session")
}

fn fact_ids(s: &Session<String>) -> Vec<String> {
    s.facts
        .iter()
        .map(|f| format!("{}:{}", f.tool, f.args))
        .collect()
}

#[tokio::test]
async fn evidence_already_fetched() {
    let mut m = Scripted::new(vec![call("receiver:x"), answer()]);
    let s = guarded("g-fetched", &mut m, &mixed(), 6, &["receiver"]).await;
    assert!(answered(&s));
    assert!(!s.forced);
    assert_eq!(s.calls, 2);
    assert_eq!(m.must, vec![false, false]);
}

#[tokio::test]
async fn forced_evidence_call() {
    let mut m = Scripted::new(vec![
        call("callers:f"),
        answer(),
        call("open:a.py#db"),
        answer(),
    ]);
    let s = guarded("g-forced", &mut m, &mixed(), 6, &["receiver", "open"]).await;
    assert!(answered(&s));
    assert_eq!(m.offered[2], vec!["open:a.py#db", "receiver:x"]);
    assert_eq!(m.must, vec![false, false, true, false]);
    assert_eq!(fact_ids(&s), vec!["callers:f", "open:a.py#db"]);
    assert_eq!(s.calls, 4);
}

#[tokio::test]
async fn answer_on_forced_call_accepted() {
    let mut m = Scripted::new(vec![answer(), answer()]);
    let s = guarded("g-answer-forced", &mut m, &mixed(), 6, &["open"]).await;
    assert!(answered(&s));
    assert_eq!(m.must, vec![false, true]);
    assert!(s.facts.is_empty());
}

#[tokio::test]
async fn at_most_one_forced_call() {
    // After the forced fact the guard is satisfied; a second unbacked
    // answer would need a new tool, but none is forced again.
    let mut m = Scripted::new(vec![answer(), call("open:a.py#db"), answer()]);
    let s = guarded("g-once", &mut m, &mixed(), 6, &["open"]).await;
    assert!(answered(&s));
    assert!(s.forced);
    assert_eq!(m.must, vec![false, true, false]);
}

#[tokio::test]
async fn forced_call_off_the_list_keeps_the_answer() {
    let mut m = Scripted::new(vec![answer(), call("callers:f")]);
    let s = guarded("g-unoffered", &mut m, &mixed(), 6, &["open"]).await;
    assert!(answered(&s), "{:?}", s.outcome);
    assert!(s.facts.is_empty());
    assert_eq!(s.calls, 2);
}

#[tokio::test]
async fn no_evidence_tool_offered() {
    let tools = Mixed(vec!["callers:f", "service:own"]);
    let mut m = Scripted::new(vec![call("callers:f"), answer()]);
    let s = guarded("g-none-offered", &mut m, &tools, 6, &["receiver"]).await;
    assert!(answered(&s));
    assert_eq!(s.calls, 2);
}

#[tokio::test]
async fn budget_spent_forces_nothing() {
    let mut m = Scripted::new(vec![call("callers:f"), answer()]);
    let s = guarded("g-budget", &mut m, &mixed(), 1, &["open"]).await;
    assert!(answered(&s));
    assert_eq!(s.calls, 2);
    assert_eq!(m.must, vec![false, false]);
}

#[tokio::test]
async fn answer_not_guarded() {
    let reply = Ok(Reply {
        step: Step::Final(Answer {
            value: "svc-a".to_string(),
            confidence: None,
            note: None,
        }),
        input_tokens: 1,
        output_tokens: 1,
    });
    let mut m = Scripted::new(vec![reply]);
    let s = guarded("g-unguarded-answer", &mut m, &mixed(), 6, &["open"]).await;
    assert!(answered(&s));
    assert_eq!(s.calls, 1);
}

#[tokio::test]
async fn guard_changes_hash_unguarded_keeps_it() {
    let path = temp_log("g-hash");
    let log = Log::open(&path).expect("open log");
    let tools = mixed();
    let mut m = Scripted::new(vec![answer()]);
    run_session(&key("P"), "task", &mut m, &tools, 6, &log)
        .await
        .expect("session");
    let guard = Needs(&["open"]);
    let mut m = Scripted::new(vec![answer(), answer()]);
    let s = run_guarded_session(&key("P"), "task", &mut m, &tools, 6, Some(&guard), &log)
        .await
        .expect("session");
    assert!(
        !s.replayed,
        "guarded run must not replay the unguarded line"
    );

    let text = std::fs::read_to_string(&path).expect("read log");
    let hashes: Vec<String> = text
        .lines()
        .map(|l| {
            serde_json::from_str::<serde_json::Value>(l).expect("json")["prompt_hash"].to_string()
        })
        .collect();
    assert_eq!(
        hashes[0],
        format!("\"{}\"", prompt_hash("fake-1", 6, "task"))
    );
    assert_ne!(hashes[0], hashes[1]);
}
