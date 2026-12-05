## ADDED Requirements

### Requirement: Answer guard
A session MAY run with an answer guard. A guard has an id. Given an answer value, it returns either nothing or a set of evidence tools that must back that answer. The guard SHALL NOT depend on any protocol, language or stage.

When the model gives a final answer that the guard backs with evidence tools:
- If a recorded fact came from one of those tools, the loop SHALL accept the answer.
- Otherwise, if no forced call was made yet in the session, the budget is not used, and an offered option belongs to those tools, the loop SHALL NOT accept the answer. It SHALL make one more model call that offers only those options and requires a tool call. A tool call then records a fact, and the session goes on as usual. If the model gives a final answer instead, the loop accepts it. If it calls an option the forced call did not offer, the loop accepts the answer it held back.
- Otherwise, the loop SHALL accept the answer.

A forced call SHALL count as a model call and its fact toward the budget, like any other. The loop SHALL force at most one call per session, and the session SHALL record whether it forced one. The stage decides what an accepted answer without evidence means. A session without a guard SHALL behave as before.

#### Scenario: Evidence already fetched
- **WHEN** the guard needs tool `receiver`, the session already recorded a `receiver` fact, and the model answers
- **THEN** the session ends with that answer and makes no extra call

#### Scenario: Forced evidence call
- **WHEN** the guard needs tools `receiver` and `open`, no such fact is recorded, `open:a.py#db` is offered, and the model answers after one `callers` fact
- **THEN** the loop makes one more call that offers only `open:a.py#db` and the other `receiver` and `open` options, and requires a tool call

#### Scenario: Answer after the forced fact
- **WHEN** the forced call fetches `open:a.py#db` and the next call answers
- **THEN** the session ends with that answer, and its facts include `open:a.py#db`

#### Scenario: Forced call off the list
- **WHEN** the forced call offers only `open:a.py#db` and the model calls `callers:f`
- **THEN** the session ends with the answer held back before the forced call, and records no fact for `callers:f`

#### Scenario: No evidence tool offered
- **WHEN** the guard needs tool `receiver`, no `receiver` option is offered, and the model answers
- **THEN** the session ends with that answer and makes no extra call

#### Scenario: Budget spent
- **WHEN** the guard needs tool `open`, the budget is used, and the model answers
- **THEN** the session ends with that answer and makes no extra call

#### Scenario: Answer not guarded
- **WHEN** the guard returns nothing for the answer
- **THEN** the session ends with that answer, as without a guard

## MODIFIED Requirements

### Requirement: Resume from the log
A session whose stage, subject id and prompt hash match a logged line SHALL return the logged outcome and facts without calling the model. The prompt hash SHALL change whenever the task text, the model id, the budget or the answer guard's id changes.

#### Scenario: Rerun after crash
- **WHEN** the log already holds a line for stage `matcher`, point P and the same prompt hash
- **THEN** the session returns that outcome and makes no model call

#### Scenario: Changed prompt reruns
- **WHEN** the task text for point P changes
- **THEN** the prompt hash differs and the session calls the model

#### Scenario: Changed budget reruns
- **WHEN** the verifier judged link L with budget 0 and now runs L with budget 3
- **THEN** the prompt hash differs and the session calls the model

#### Scenario: Changed adapter settings rerun
- **WHEN** a stage changes its answer options, Jev wording, Jev thresholds or the system-two system prompt
- **THEN** the adapter's model id differs, so the prompt hash differs and the session calls the model

#### Scenario: Guard added reruns
- **WHEN** point P was logged without a guard and the stage now runs it with a guard
- **THEN** the prompt hash differs and the session calls the model

#### Scenario: Errored point retried
- **WHEN** the previous run ended point P with a model error
- **THEN** the rerun calls the model for P

### Requirement: Jev adapter
The Jev adapter SHALL send one System One request per model call. The request state SHALL hold the task and every fact recorded so far, with its id, tool, arguments and output. Each request SHALL ask:
- `answer`: a choice among the answer labels plus `none`
- when tool options are offered, also `enough` (does the state suffice to answer) and `next` (a choice among the tool option ids plus `stop`)

The adapter SHALL answer when no tool options are offered, when `enough` reaches the enough threshold, when `next` is `stop`, or when `next` is missing. Otherwise it SHALL call the tool option `next` names. When the request requires a tool call, the request SHALL NOT ask `enough`, and the adapter SHALL call the tool option `next` names. It SHALL answer only when `next` is `stop` or missing. An answer SHALL take the picked label when its probability reaches the answer threshold, with that probability as its confidence. Otherwise it SHALL take the `none` value, with the picked label and its probability in the note. The enough threshold SHALL default to 0.7 and the answer threshold to 0.5. The `next` choice SHALL hold at most the first 254 offered tool options, in the order offered, plus `stop`. An answer label `none`, a tool option id `stop`, or a duplicate label or id SHALL fail the step as a model error without calling the API.

#### Scenario: Not enough, fetch
- **WHEN** Jev answers `enough` 0.4 and `next` `open:a.py#settings`
- **THEN** the step is a call to `open:a.py#settings`

#### Scenario: Enough, answer
- **WHEN** Jev answers `enough` 0.9 and `answer` `payments` with probability 0.8
- **THEN** the step is the `payments` value with confidence 0.8

#### Scenario: Required call asks no enough
- **WHEN** the request requires a tool call and Jev answers `next` `open:a.py#db`
- **THEN** the request asked only `answer` and `next`, and the step is a call to `open:a.py#db`

#### Scenario: Unsure answer abstains
- **WHEN** Jev must answer and picks `payments` with probability 0.3
- **THEN** the step is the `none` value with note `below 0.5: payments 0.3`

#### Scenario: Stop
- **WHEN** Jev answers `next` `stop`
- **THEN** the step is a final answer

#### Scenario: No options, answer only
- **WHEN** a call offers no tool options
- **THEN** the request asks only `answer`, and the step is a final answer

#### Scenario: Too many options
- **WHEN** a call offers 300 tool options
- **THEN** `next` offers the first 254 of them plus `stop`

#### Scenario: Reserved or duplicate id
- **WHEN** a stage offers an answer labelled `none`
- **THEN** the step fails as a model error and no request is sent

### Requirement: System-two adapter
The system-two adapter SHALL send one chat request per model call to a configured OpenAI-compatible endpoint and model. The request SHALL carry the task, every fact recorded so far, the offered tool options and the answer options. It SHALL ask for a JSON reply holding one pick and a note. The pick SHALL be restricted by schema to the offered tool option ids, the answer labels and `none`. When no tool options are offered, the pick SHALL be restricted to the answer labels and `none`. When the request requires a tool call, the pick SHALL be restricted to the offered tool option ids, and the request SHALL list no answer options. A pick of `none` SHALL be a final answer with the `none` value. A pick of any tool id SHALL be returned as a call, so the loop rejects unoffered ids and ends a spent budget as budget exhausted. A pick of an answer label SHALL be a final answer with the reply's note and no confidence. A reply that is not valid JSON of that shape SHALL be a model error.

#### Scenario: Call after budget spent
- **WHEN** no tool options are offered and the reply picks a tool id anyway
- **THEN** the step is a call, and the session ends as budget exhausted

#### Scenario: Pick a tool
- **WHEN** the reply is `{"pick": "open:a.py#settings", "note": "need the base URL"}`
- **THEN** the step is a call to `open:a.py#settings`

#### Scenario: Required call
- **WHEN** the request requires a tool call and offers `open:a.py#db`
- **THEN** the schema allows only `open:a.py#db`, so the step is a call

#### Scenario: Pick an answer
- **WHEN** the reply picks the answer label `payments` with note "settings.mds_url points to payments"
- **THEN** the step is the `payments` value with that note

#### Scenario: Tool id and label never collide
- **WHEN** a tool option id equals an answer label
- **THEN** the reply still maps unambiguously to either the call or the answer

#### Scenario: Unparsable reply
- **WHEN** the reply content is not JSON
- **THEN** the step fails as a model error
