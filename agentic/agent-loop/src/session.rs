//! One session: ask, fetch, ask again, until an answer, the budget, or an error.

use std::collections::BTreeSet;
use std::io;

use agentic_models::{Fact, FactId};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::log::{Log, prompt_hash, sha_hex};
use crate::protocol::{Answer, Guard, Model, Request, Step, ToolOption, Tools};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Outcome<A> {
    Answer(Answer<A>),
    BudgetExhausted,
    /// Provider failure or invalid reply; never logged.
    ModelError(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session<A> {
    pub outcome: Outcome<A>,
    pub facts: Vec<Fact>,
    pub calls: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// An answer lacked the guard's evidence, so one call was forced.
    #[serde(default)]
    pub forced: bool,
    /// Read from the log, no model call.
    #[serde(skip)]
    pub replayed: bool,
}

/// Subject = point id (matcher, rematcher) or link id (verifier).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionKey {
    pub stage: String,
    pub subject: String,
}

/// Replays a logged session on a key + hash hit; otherwise talks to the model
/// and logs the session unless it ended with a model error.
pub async fn run_session<A, M, T>(
    key: &SessionKey,
    task: &str,
    model: &mut M,
    tools: &T,
    budget: usize,
    log: &Log,
) -> io::Result<Session<A>>
where
    A: Serialize + DeserializeOwned,
    M: Model<A>,
    T: Tools,
{
    run_guarded_session(key, task, model, tools, budget, None, log).await
}

/// `run_session` with an optional answer guard: an answer the guard backs
/// with tools, but no fact from them, gets one forced call to those tools.
pub async fn run_guarded_session<A, M, T>(
    key: &SessionKey,
    task: &str,
    model: &mut M,
    tools: &T,
    budget: usize,
    guard: Option<&dyn Guard<A>>,
    log: &Log,
) -> io::Result<Session<A>>
where
    A: Serialize + DeserializeOwned,
    M: Model<A>,
    T: Tools,
{
    let hash = session_hash(model.id(), budget, task, guard);
    if let Some(mut session) = log.lookup(key, &hash) {
        session.replayed = true;
        return Ok(session);
    }
    let session = converse(task, model, tools, budget, guard).await;
    if !matches!(session.outcome, Outcome::ModelError(_)) {
        log.append(key, &hash, &session)?;
    }
    Ok(session)
}

/// Unguarded: `prompt_hash` unchanged, so older logs still replay.
fn session_hash<A>(
    model_id: &str,
    budget: usize,
    task: &str,
    guard: Option<&dyn Guard<A>>,
) -> String {
    let hash = prompt_hash(model_id, budget, task);
    match guard {
        Some(g) => sha_hex(&format!("{hash}\0{}", g.id())),
        None => hash,
    }
}

async fn converse<A, M: Model<A>, T: Tools>(
    task: &str,
    model: &mut M,
    tools: &T,
    budget: usize,
    guard: Option<&dyn Guard<A>>,
) -> Session<A> {
    let mut s = Session::start();
    let mut taken = BTreeSet::new();
    // Options of the one forced call, set when an answer lacks evidence.
    let mut forced: Option<Vec<ToolOption>> = None;
    // The answer put on hold by the forced call.
    let mut held: Option<Answer<A>> = None;
    loop {
        let must_call = forced.is_some();
        let options = match forced.take() {
            Some(evidence) => evidence,
            None if s.facts.len() < budget => tools.available(&taken),
            None => vec![],
        };
        let outcome = match ask(model, task, &mut s, &options, must_call).await {
            Err(e) => Outcome::ModelError(e),
            Ok(Step::Final(answer)) => {
                let evidence = match s.forced {
                    true => None,
                    false => unbacked(guard, &answer.value, &s.facts, &options),
                };
                match evidence {
                    Some(evidence) => {
                        forced = Some(evidence);
                        held = Some(answer);
                        s.forced = true;
                        continue;
                    }
                    None => Outcome::Answer(answer),
                }
            }
            // Budget spent or nothing left to fetch.
            Ok(Step::Call(_)) if options.is_empty() => Outcome::BudgetExhausted,
            Ok(Step::Call(id)) => match options.iter().find(|o| o.id == id) {
                Some(option) => {
                    record_fact(&mut s.facts, tools, option);
                    taken.insert(id);
                    continue;
                }
                // A forced call off the evidence list keeps the held answer.
                None => match held.take().filter(|_| must_call) {
                    Some(answer) => Outcome::Answer(answer),
                    None => Outcome::ModelError(format!("call to unoffered option {id}")),
                },
            },
        };
        s.outcome = outcome;
        return s;
    }
}

/// The offered options from the guard's evidence tools, when `answer` needs
/// evidence and no fact from those tools is recorded. `options` is empty once
/// the budget is spent, so a spent budget forces nothing.
fn unbacked<A>(
    guard: Option<&dyn Guard<A>>,
    answer: &A,
    facts: &[Fact],
    options: &[ToolOption],
) -> Option<Vec<ToolOption>> {
    let needed = guard?.evidence(answer)?;
    if facts.iter().any(|f| needed.contains(&f.tool.as_str())) {
        return None;
    }
    let evidence: Vec<ToolOption> = options
        .iter()
        .filter(|o| needed.contains(&o.tool.as_str()))
        .cloned()
        .collect();
    (!evidence.is_empty()).then_some(evidence)
}

/// One model call; counts it and its tokens.
async fn ask<A, M: Model<A>>(
    model: &mut M,
    task: &str,
    s: &mut Session<A>,
    options: &[ToolOption],
    must_call: bool,
) -> Result<Step<A>, String> {
    let request = Request {
        task,
        facts: &s.facts,
        options,
        must_call,
    };
    let reply = model.step(&request).await?;
    s.calls += 1;
    s.input_tokens += reply.input_tokens;
    s.output_tokens += reply.output_tokens;
    Ok(reply.step)
}

/// Runs the tool and records its output as the next `fN`.
fn record_fact<T: Tools>(facts: &mut Vec<Fact>, tools: &T, option: &ToolOption) {
    facts.push(Fact {
        id: FactId(format!("f{}", facts.len() + 1)),
        tool: option.tool.clone(),
        args: option.args.clone(),
        text: tools.run(option),
    });
}

impl<A> Session<A> {
    fn start() -> Self {
        Self {
            outcome: Outcome::BudgetExhausted,
            facts: vec![],
            calls: 0,
            input_tokens: 0,
            output_tokens: 0,
            forced: false,
            replayed: false,
        }
    }
}
