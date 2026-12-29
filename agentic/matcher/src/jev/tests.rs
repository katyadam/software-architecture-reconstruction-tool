use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use agent_loop::adapters::Answers;
use agent_loop::{Answer, Guard, Log, Model, Outcome, Reply, Request, Session, Step};
use agentic_models::{
    ConnectionPoint, ExcludedReason, Fact, FactId, MatchSource, PointId, ServiceId, UnmatchedReason,
};
use agentic_tools::ToolCtx;
use extractor_runtime::pipeline::facts::test_fixtures::{ORIGIN, World, world};
use extractor_runtime::pipeline::pass3::OperandBindings;
use models::{Endpoint, HttpMethod, RestCall};

use super::guard::{CALLER_SIDE, OwnService, unbacked};
use super::outcome::{self, Resolved, Sessions};
use super::{JevCtx, JevFactory, Pick, Stage, Target, answers, resolve, task};
use crate::plan::Pending;
use crate::points::{endpoint, rest_call};
use crate::services::Services;

const TARGET: &str = "http://mds:8000/v3/cases/7";

fn ep(service: &str, method: HttpMethod, uri: &str) -> ConnectionPoint {
    let e = Endpoint {
        http_method: method,
        uri: uri.into(),
        function_name: format!("h_{}", uri.len()),
        file_path: format!("/proj/{service}/api.py"),
        ..Default::default()
    };
    endpoint(e, ServiceId(service.into()))
}

fn call() -> ConnectionPoint {
    let rc = RestCall {
        function_name: "fetch_case".into(),
        function_hash: "h1".into(),
        http_method: HttpMethod::GET,
        target_uri: "self._mds_url + case_id".into(),
        file_path: ORIGIN.into(),
        ..Default::default()
    };
    rest_call(rc, ServiceId("caller".into()), TARGET)
}

fn pending(candidates: Vec<ConnectionPoint>) -> Pending {
    Pending {
        call: call(),
        target: TARGET.into(),
        candidates,
    }
}

fn bindings() -> OperandBindings {
    BTreeMap::from([("self._mds_url".to_string(), "settings.mds_url".to_string())])
}

fn mds() -> Vec<ConnectionPoint> {
    vec![
        ep("mds", HttpMethod::GET, "/v3/cases/{id}"),
        ep("mds", HttpMethod::POST, "/v3/cases"),
    ]
}

// --- task text ---

#[test]
fn task_lists_bindings_and_candidates() {
    let eps = mds();
    let p = pending(vec![eps[0].clone()]);
    let code = "self._client.get(\n        self._mds_url + case_id)";
    let text = task::service_task(&p, Some(&bindings()), Some(code));
    let expected = format!(
        "call: GET self._mds_url + case_id\n\
         code: self._client.get( self._mds_url + case_id)\n\
         substituted: {TARGET}\n\
         from: caller, {ORIGIN}, fetch_case\n\
         binding: self._mds_url = settings.mds_url\n\
         candidate: {} | mds | GET /v3/cases/{{id}}",
        eps[0].id.0
    );
    assert_eq!(text, expected);
    let endpoint = task::endpoint_task(&text, "mds");
    assert!(endpoint.ends_with("\npicked service: mds"));
}

#[test]
fn task_without_candidate() {
    let text = task::service_task(&pending(vec![]), None, None);
    assert!(text.ends_with("\ncandidate: none"), "{text}");
    assert!(!text.contains("binding:") && !text.contains("code:"));
    let long = "x".repeat(400);
    let text = task::service_task(&pending(vec![]), None, Some(&long));
    assert!(
        text.contains(&format!("code: {} ...\n", "x".repeat(300))),
        "{text}"
    );
}

// --- answer sets ---

fn labels(a: &Answers<Pick>) -> Vec<&str> {
    a.options.iter().map(|o| o.label.as_str()).collect()
}

#[test]
fn services_need_a_receiver_of_the_protocol() {
    let w = world();
    let eps = mds();
    let receivers: Vec<&ConnectionPoint> = eps.iter().collect();
    let a = answers::services(&call(), &w.config.service_descriptions, &receivers);
    assert_eq!(labels(&a), vec!["mds", "external", "not-a-service"]);
    assert_eq!(a.options[0].description, "2 Http receivers");
    assert_eq!(a.options[1].value, Some(Target::External));
    assert_eq!(a.options[2].value, Some(Target::NotAService));
    assert_eq!(a.none, None);
}

#[test]
fn service_named_like_a_fixed_answer_collides() {
    // The duplicate label makes the Jev adapter fail the session as a
    // model error (`reserved_or_duplicate_ids_are_errors` in agent-loop).
    let mut w = world();
    let sd = &mut w.config.service_descriptions[1];
    sd.name = "external".into();
    let eps = [ep("external", HttpMethod::GET, "/x")];
    let receivers: Vec<&ConnectionPoint> = eps.iter().collect();
    let a = answers::services(&call(), &w.config.service_descriptions, &receivers);
    assert_eq!(labels(&a), vec!["external", "external", "not-a-service"]);
}

#[test]
fn service_wording_rules_out_local_calls() {
    let answer = Stage::Service.wording().answer;
    for word in [
        "data-store client",
        "cache",
        "SDK",
        "not-a-service",
        "own receivers",
    ] {
        assert!(answer.contains(word), "{word} missing: {answer}");
    }
    assert!(!Stage::Endpoint.wording().answer.contains("not-a-service"));
}

#[test]
fn service_wording_names_no_protocol() {
    let w = Stage::Service.wording();
    let criteria = &w.enough_criteria;
    for text in [&w.answer, &w.enough, &criteria.yes, &criteria.no] {
        assert!(!text.to_lowercase().contains("http"), "{text}");
    }
    assert!(criteria.yes.contains("over the network"));
}

// --- own-service guard ---

fn fact(tool: &str) -> Fact {
    Fact {
        id: FactId("f1".into()),
        tool: tool.into(),
        args: String::new(),
        text: String::new(),
    }
}

#[test]
fn guard_backs_only_own_service() {
    let g = OwnService::new("caller");
    let point = |s: &str| Some(Target::Point(s.into()));
    assert_eq!(g.evidence(&point("caller")), Some(CALLER_SIDE));
    for other in [
        point("mds"),
        Some(Target::External),
        Some(Target::NotAService),
        None,
    ] {
        assert_eq!(g.evidence(&other), None, "{other:?}");
    }
    assert_eq!(g.id(), "own-service:receiver,open,imports");
}

#[test]
fn unbacked_needs_a_caller_side_fact() {
    let facts = [fact("callers"), fact("service")];
    assert!(unbacked("caller", "caller", &facts));
    assert!(!unbacked("mds", "caller", &facts));
    for tool in CALLER_SIDE {
        assert!(!unbacked(
            "caller",
            "caller",
            &[fact("callers"), fact(tool)]
        ));
    }
}

#[test]
fn endpoints_filter_method() {
    let eps = mds();
    let receivers: Vec<&ConnectionPoint> = eps.iter().collect();
    let a = answers::endpoints(&call(), "mds", &receivers);
    assert_eq!(labels(&a), vec!["e1"]);
    assert_eq!(a.options[0].value, Some(Target::Point(eps[0].id.0.clone())));
    assert!(
        answers::endpoints(&call(), "auth", &receivers)
            .options
            .is_empty()
    );
}

#[test]
fn endpoints_capped_to_closest() {
    let mut eps: Vec<ConnectionPoint> = (0..300)
        .map(|i| ep("mds", HttpMethod::GET, &format!("/zz/q{i:03}/w")))
        .collect();
    eps.push(ep("mds", HttpMethod::GET, "/v3/cases/{id}"));
    let receivers: Vec<&ConnectionPoint> = eps.iter().collect();
    let a = answers::endpoints(&call(), "mds", &receivers);
    assert_eq!(a.options.len(), 254);
    let close = Some(Target::Point(eps[300].id.0.clone()));
    assert!(a.options.iter().any(|o| o.value == close));
}

// --- outcome table ---

fn session(outcome: Outcome<Pick>, facts: usize) -> Session<Pick> {
    session_with(outcome, facts, "similar")
}

/// `facts` facts, all from `tool`.
fn session_with(outcome: Outcome<Pick>, facts: usize, tool: &str) -> Session<Pick> {
    let fact = |i: usize| Fact {
        id: FactId(format!("f{i}")),
        tool: tool.into(),
        args: String::new(),
        text: format!("row {i}"),
    };
    Session {
        outcome,
        facts: (1..=facts).map(fact).collect(),
        calls: facts + 1,
        input_tokens: 0,
        output_tokens: 0,
        forced: false,
        replayed: false,
    }
}

fn answer(value: Option<&str>, confidence: f64) -> Outcome<Pick> {
    Outcome::Answer(Answer {
        value: value.map(|v| match v {
            "external" => Target::External,
            "not-a-service" => Target::NotAService,
            id => Target::Point(id.to_string()),
        }),
        confidence: Some(confidence),
        note: value.is_none().then(|| "below 0.5: mds 0.3".to_string()),
    })
}

/// Resolves one point from its two session outcomes.
fn decide(service: Outcome<Pick>, endpoint: Option<Outcome<Pick>>) -> Resolved {
    decide_with(service, endpoint, "similar")
}

/// `decide`, with the service session's facts from `tool`.
fn decide_with(service: Outcome<Pick>, endpoint: Option<Outcome<Pick>>, tool: &str) -> Resolved {
    let w = world();
    let eps = mds();
    let receivers: Vec<&ConnectionPoint> = eps.iter().collect();
    let p = pending(vec![eps[0].clone(), eps[1].clone()]);
    let service = session_with(service, 2, tool);
    let endpoint = endpoint.map(|o| session(o, 1));
    let s = Sessions {
        service: &service,
        endpoint: endpoint.as_ref(),
        receivers: &receivers,
    };
    outcome::resolve(&p, &s, &Services::new(&w.config.service_descriptions))
}

fn unmatched_reason(r: Resolved) -> (UnmatchedReason, String) {
    match r {
        Resolved::Unmatched(u) => (u.reason, u.note),
        _ => panic!("expected unmatched"),
    }
}

#[test]
fn non_service_picks_are_excluded_with_facts() {
    for (pick, reason) in [
        ("not-a-service", ExcludedReason::NotAService),
        ("external", ExcludedReason::External),
    ] {
        let Resolved::Excluded(e) = decide(answer(Some(pick), 0.9), None) else {
            panic!("expected excluded");
        };
        let note = format!(
            "confidence 0.9; candidates: {}, {}",
            mds()[0].id.0,
            mds()[1].id.0
        );
        assert_eq!((e.reason, e.note), (reason, note));
        assert_eq!(e.point.id, call().id);
        let ids: Vec<_> = e.evidence.iter().map(|f| f.id.0.as_str()).collect();
        assert_eq!(ids, vec!["f1", "f2"]);
    }
}

#[test]
fn endpoint_picked_links_receiver_with_renumbered_evidence() {
    let id = mds()[0].id.0.clone();
    let r = decide(answer(Some("mds"), 0.9), Some(answer(Some(&id), 0.8)));
    let Resolved::Link(target, link) = r else {
        panic!("expected link");
    };
    assert_eq!(target, ServiceId("mds".into()));
    assert_eq!(link.receiver.map(|r| r.id.0), Some(id));
    assert_eq!(
        (link.match_source, link.confidence),
        (MatchSource::Jev, Some(0.8))
    );
    let ids: Vec<_> = link.evidence.iter().map(|f| f.id.0.as_str()).collect();
    assert_eq!(ids, vec!["f1", "f2", "f3"]);
    assert_eq!(link.evidence[2].text, "row 1");
}

#[test]
fn endpoint_none_or_budget_or_skipped_links_service() {
    for endpoint in [
        Some(answer(None, 0.3)),
        Some(Outcome::BudgetExhausted),
        None,
    ] {
        let Resolved::Link(target, link) = decide(answer(Some("mds"), 0.9), endpoint) else {
            panic!("expected link");
        };
        assert_eq!(target, ServiceId("mds".into()));
        assert!(link.receiver.is_none());
        assert_eq!(link.confidence, Some(0.9));
    }
}

#[test]
fn own_service_link_is_reflexive() {
    let Resolved::Link(_, link) = decide_with(answer(Some("caller"), 0.9), None, "open") else {
        panic!("expected link");
    };
    assert_eq!(link.kind, agentic_models::InteractionKind::Reflexive);
    let Resolved::Link(_, other) = decide(answer(Some("mds"), 0.9), None) else {
        panic!("expected link");
    };
    assert_eq!(other.kind, agentic_models::InteractionKind::Business);
}

#[test]
fn own_service_without_caller_side_facts_is_unbacked() {
    let r = decide_with(answer(Some("caller"), 0.9), None, "callers");
    let Resolved::Unmatched(u) = r else {
        panic!("expected unmatched");
    };
    assert_eq!(
        (u.reason, u.note.as_str()),
        (UnmatchedReason::Unbacked, "confidence 0.9")
    );
    assert_eq!(u.evidence.len(), 2);
}

#[test]
fn unknown_endpoint_id_keeps_service_confidence() {
    let r = decide(answer(Some("mds"), 0.9), Some(answer(Some("gone"), 0.8)));
    let Resolved::Link(_, link) = r else {
        panic!("expected link");
    };
    assert!(link.receiver.is_none());
    assert_eq!(link.confidence, Some(0.9));
}

#[test]
fn endpoint_model_error_is_unmatched() {
    let r = decide(
        answer(Some("mds"), 0.9),
        Some(Outcome::ModelError("jev: 503".into())),
    );
    assert_eq!(
        unmatched_reason(r),
        (UnmatchedReason::ModelError, "jev: 503".into())
    );
}

#[test]
fn service_outcomes_unmatched() {
    let cases = [
        (
            answer(None, 0.3),
            UnmatchedReason::NoFit,
            "below 0.5: mds 0.3",
        ),
        (
            Outcome::BudgetExhausted,
            UnmatchedReason::BudgetExhausted,
            "",
        ),
        (
            Outcome::ModelError("boom".into()),
            UnmatchedReason::ModelError,
            "boom",
        ),
    ];
    for (outcome, reason, note) in cases {
        let r = decide(outcome, None);
        let Resolved::Unmatched(u) = r else {
            panic!("expected unmatched");
        };
        assert_eq!((u.reason, u.note.as_str()), (reason, note));
        assert_eq!(u.tried.len(), 2);
        assert_eq!(u.evidence.len(), 2);
    }
}

// --- end to end with a scripted model ---

/// Fetches the first offered fact once, then picks a label or fails. On a
/// forced call it records the offered ids and, if `comply`, fetches the first.
struct Scripted<'a> {
    answers: Answers<Pick>,
    pick: Result<&'static str, &'static str>,
    calls: &'a AtomicUsize,
    comply: bool,
    forced: &'a Mutex<Vec<Vec<String>>>,
}

impl Model<Pick> for Scripted<'_> {
    fn id(&self) -> &str {
        "scripted"
    }

    async fn step(&mut self, req: &Request<'_>) -> Result<Reply<Pick>, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if req.must_call {
            let ids = req.options.iter().map(|o| o.id.clone()).collect();
            self.forced.lock().expect("lock").push(ids);
        }
        let step = match (req.facts.is_empty(), req.options.first()) {
            (_, Some(o)) if req.must_call && self.comply => Step::Call(o.id.clone()),
            (true, Some(o)) => Step::Call(o.id.clone()),
            _ => Step::Final(Answer {
                value: self.value()?,
                confidence: Some(0.8),
                note: None,
            }),
        };
        Ok(Reply {
            step,
            input_tokens: 10,
            output_tokens: 1,
        })
    }
}

impl Scripted<'_> {
    fn value(&self) -> Result<Pick, String> {
        let label = self.pick.map_err(str::to_string)?;
        if label == "none" {
            return Ok(None);
        }
        let found = self.answers.options.iter().find(|o| o.label == label);
        found
            .map(|o| o.value.clone())
            .ok_or(format!("no label {label}"))
    }
}

struct Script {
    service: Result<&'static str, &'static str>,
    endpoint: Result<&'static str, &'static str>,
    calls: AtomicUsize,
    comply: bool,
    /// Offered ids of each forced call.
    forced: Mutex<Vec<Vec<String>>>,
}

impl Script {
    fn new(
        service: Result<&'static str, &'static str>,
        endpoint: Result<&'static str, &'static str>,
    ) -> Self {
        Self {
            service,
            endpoint,
            calls: AtomicUsize::new(0),
            comply: true,
            forced: Mutex::new(vec![]),
        }
    }
}

impl JevFactory for Script {
    type M<'a> = Scripted<'a>;

    fn model(&self, stage: Stage, answers: Answers<Pick>) -> Scripted<'_> {
        let pick = match stage {
            Stage::Service => self.service,
            Stage::Endpoint => self.endpoint,
        };
        Scripted {
            answers,
            pick,
            calls: &self.calls,
            comply: self.comply,
            forced: &self.forced,
        }
    }
}

fn temp_log(name: &str) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("matcher-jev-{}-{name}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

/// Runs one pending point through `resolve` on `log`.
async fn run(w: &World, script: &Script, log: &Log) -> super::JevResult {
    run_with(w, mds(), script, log).await
}

async fn run_with(
    w: &World,
    eps: Vec<ConnectionPoint>,
    script: &Script,
    log: &Log,
) -> super::JevResult {
    let receivers: Vec<&ConnectionPoint> = eps.iter().collect();
    let p = pending(eps.clone());
    let bound: HashMap<PointId, OperandBindings> = HashMap::from([(p.call.id.clone(), bindings())]);
    let ctx = JevCtx {
        tools: ToolCtx {
            project: &w.ir,
            config: &w.config,
            constants: &w.env,
            receivers: &receivers,
        },
        attribution: &Default::default(),
        bindings: &bound,
    };
    resolve(&[p], &ctx, script, log).await.expect("resolve")
}

#[tokio::test]
async fn end_to_end_outcomes() {
    let w = world();
    let cases = [
        (Ok("caller"), Ok("e1"), "Unbacked"),
        (Ok("mds"), Ok("e1"), "receiver"),
        (Ok("mds"), Ok("none"), "service"),
        (Ok("none"), Ok("e1"), "NoFit"),
        (Err("jev: 503"), Ok("e1"), "ModelError"),
        (Ok("external"), Ok("e1"), "External"),
        (Ok("not-a-service"), Ok("e1"), "NotAService"),
    ];
    let mut total = crate::JevMetrics::default();
    for (i, (service, endpoint, want)) in cases.into_iter().enumerate() {
        let log = Log::open(&temp_log(&format!("e2e-{i}"))).expect("log");
        let mut script = Script::new(service, endpoint);
        script.comply = false;
        let out = run_with(&w, with_own(), &script, &log).await;
        let got = match (
            out.links.first(),
            out.unmatched.first(),
            out.excluded.first(),
        ) {
            (Some((_, l)), ..) if l.receiver.is_some() => "receiver".to_string(),
            (Some(_), ..) => "service".to_string(),
            (_, Some(u), _) => format!("{:?}", u.reason),
            (.., Some(e)) => format!("{:?}", e.reason),
            _ => panic!("no outcome"),
        };
        assert_eq!(got, want);
        if want == "receiver" {
            let link = &out.links[0].1;
            let tools: Vec<_> = link.evidence.iter().map(|f| f.id.0.as_str()).collect();
            assert_eq!(tools, vec!["f1", "f2"]);
            assert_eq!(link.evidence[0].tool, "define");
        }
        let m = out.metrics;
        total.initiators += m.initiators;
        total.sessions += m.sessions;
        total.receiver_links += m.receiver_links;
        total.service_links += m.service_links;
        for (k, v) in m.unmatched {
            *total.unmatched.entry(k).or_default() += v;
        }
        for (k, v) in m.excluded {
            *total.excluded.entry(k).or_default() += v;
        }
    }
    assert_eq!(total.initiators, 7);
    // Two sessions each for the receiver and service cases, one for the rest:
    // no endpoint session after `external`, `not-a-service` or an unbacked pick.
    assert_eq!(total.sessions, 9);
    assert_eq!((total.receiver_links, total.service_links), (1, 1));
    let reasons: Vec<_> = total.unmatched.into_iter().collect();
    assert_eq!(
        reasons,
        vec![
            ("ModelError".into(), 1),
            ("NoFit".into(), 1),
            ("Unbacked".into(), 1)
        ]
    );
    let excluded: Vec<_> = total.excluded.into_iter().collect();
    assert_eq!(
        excluded,
        vec![("External".into(), 1), ("NotAService".into(), 1)]
    );
}

/// `mds()` plus a GET receiver in the caller's own service.
fn with_own() -> Vec<ConnectionPoint> {
    let mut eps = mds();
    eps.push(ep("caller", HttpMethod::GET, "/v3/cases/{id}"));
    eps
}

#[tokio::test]
async fn own_service_pick_forces_a_caller_side_fact() {
    let w = world();
    let script = Script::new(Ok("caller"), Ok("e1"));
    let log = Log::open(&temp_log("own-forced")).expect("log");
    let out = run_with(&w, with_own(), &script, &log).await;
    let forced = script.forced.lock().expect("lock").clone();
    assert_eq!(forced.len(), 1, "one forced call");
    assert!(!forced[0].is_empty());
    for id in &forced[0] {
        let tool = id.split(':').next().unwrap_or_default();
        assert!(
            CALLER_SIDE.contains(&tool),
            "{id} offered on the forced call"
        );
    }
    // The forced fact backs the pick: a reflexive link, endpoint session run.
    let (target, link) = &out.links[0];
    assert_eq!(target, &ServiceId("caller".into()));
    assert_eq!(link.kind, agentic_models::InteractionKind::Reflexive);
    assert_eq!(out.metrics.sessions, 2);
    assert_eq!(out.metrics.forced_calls, 1);
}

#[tokio::test]
async fn other_picks_are_not_guarded() {
    let w = world();
    for pick in ["mds", "not-a-service"] {
        let script = Script::new(Ok(pick), Ok("e1"));
        let log = Log::open(&temp_log(&format!("unguarded-{pick}"))).expect("log");
        run_with(&w, with_own(), &script, &log).await;
        assert!(script.forced.lock().expect("lock").is_empty(), "{pick}");
    }
}

#[tokio::test]
async fn rerun_replays_every_session() {
    let w = world();
    let path = temp_log("replay");
    let first = Script::new(Ok("mds"), Ok("e1"));
    let out = run(&w, &first, &Log::open(&path).expect("log")).await;
    assert!(first.calls.load(Ordering::SeqCst) > 0);
    let again = Script::new(Ok("mds"), Ok("e1"));
    let replay = run(&w, &again, &Log::open(&path).expect("log")).await;
    assert_eq!(again.calls.load(Ordering::SeqCst), 0);
    assert_eq!(replay.metrics.replayed, 2);
    assert_eq!(replay.links[0].1.evidence, out.links[0].1.evidence);
    assert_eq!(replay.metrics.input_tokens, out.metrics.input_tokens);
}

#[tokio::test]
async fn no_service_with_receivers_skips_jev() {
    let w = world();
    let script = Script::new(Ok("mds"), Ok("e1"));
    let log = Log::open(&temp_log("no-service")).expect("log");
    let out = run_with(&w, vec![], &script, &log).await;
    assert_eq!(script.calls.load(Ordering::SeqCst), 0);
    assert_eq!(out.unmatched[0].reason, UnmatchedReason::NoCandidate);
    assert_eq!(out.unmatched[0].note, "no service has Http receivers");
    assert_eq!(out.metrics.sessions, 0);
}
